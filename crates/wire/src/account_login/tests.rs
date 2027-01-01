use super::*;

const ACCOUNT: &str = "acct-example-0001";

fn events(recording: &str) -> Vec<Line> {
    recording
        .lines()
        .map(|text| line(text.as_bytes()))
        .collect()
}

fn link() -> Line {
    Line::Event(Event::Link {
        url: Secret::new(
            "https://account.cortexkit.io/v1/machine/enroll?flow_id=example-flow&open_token=example-token",
        ),
        phrase: Secret::new("copper lantern seven"),
    })
}

fn waits(wait: Wait) -> Line {
    Line::Event(Event::Waiting(wait))
}

fn done() -> Line {
    Line::Event(Event::Done {
        account: ACCOUNT.into(),
    })
}

#[test]
fn the_email_login_recordings_keep_their_events_in_order() {
    let url = "https://account.example.test/v1/machine/enroll?flow_id=01Q9GD6E00SV5N5P5DH0XAH14C&open_token=HR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0dHR0";
    let link = Line::Event(Event::Link {
        url: Secret::new(url),
        phrase: Secret::new("0123-4567-89ab"),
    });
    let code = Line::Event(Event::Code(Secret::new("6240-0849-9931")));
    let sign_in = waits(Wait::SignIn);
    let approval = waits(Wait::Approval);
    assert_eq!(
        events(fixture!("login-email-json-v1/approved.jsonl")),
        [
            link.clone(),
            sign_in.clone(),
            code.clone(),
            approval.clone(),
            Line::Event(Event::Done {
                account: "01K00000000000000000000F02".into(),
            }),
        ]
    );
    assert_eq!(
        events(fixture!("login-email-json-v1/declined.jsonl")),
        [
            link.clone(),
            sign_in.clone(),
            code.clone(),
            approval.clone(),
            Line::Event(Event::Refused(Refusal {
                code: "enrollment_cancelled".into(),
                message: "This computer was declined, on another device or through the warning email. It can ask again in 24 hours.".into(),
                retry_after: false,
                cooldown_s: None,
            })),
        ]
    );
    assert_eq!(
        events(fixture!("login-email-json-v1/resume.jsonl")),
        [Line::Event(Event::Resumed), code, approval]
    );
    assert_eq!(
        events(fixture!("login-email-json-v1/cooldown.jsonl")),
        [
            link,
            sign_in,
            Line::Event(Event::Refused(Refusal {
                code: "service_refused".into(),
                message: "An earlier request to join this computer was cancelled or declined. The account accepts a new one in 5 hours. Run the same command again then.".into(),
                retry_after: true,
                cooldown_s: Some(18_000),
            })),
        ]
    );
}

#[test]
fn only_a_successful_probe_listing_email_for_a_computer_offers_it() {
    let recording = fixture!("login-email-json-v1/methods.jsonl").as_bytes();
    assert_eq!(email_offered(Some(0), recording), Some(true));
    assert_eq!(email_offered(Some(UNKNOWN_ARGUMENTS), recording), None);
    assert_eq!(email_offered(None, b""), None);
    assert_eq!(email_offered(Some(0), b"not JSON"), None);
    assert_eq!(
        email_offered(Some(0), br#"{"v":2,"computer":["email"]}"#),
        None
    );
    assert_eq!(
        email_offered(
            Some(0),
            br#"{"v":1,"computer":["github"],"confirm":["email"]}"#
        ),
        Some(false)
    );
}

#[test]
fn every_way_a_login_ends_is_read_line_by_line() {
    assert_eq!(
        events(fixture!("ck-account-login-made-up/done.jsonl")),
        [link(), waits(Wait::SignIn), done()]
    );
    assert_eq!(
        events(fixture!("ck-account-login-made-up/done-resumed.jsonl")),
        [
            Line::Event(Event::Resumed),
            link(),
            waits(Wait::SignIn),
            done()
        ]
    );
    assert_eq!(
        events(fixture!(
            "ck-account-login-made-up/done-after-approval.jsonl"
        )),
        [
            link(),
            waits(Wait::SignIn),
            Line::Event(Event::Code(Secret::new("418207963551"))),
            waits(Wait::Approval),
            done()
        ]
    );
    assert_eq!(
        events(fixture!("ck-account-login-made-up/stopped.jsonl")),
        [link(), waits(Wait::SignIn)]
    );
    for (recording, code, message) in [
        (
            fixture!("ck-account-login-made-up/refused-account_mismatch.jsonl"),
            "account_mismatch",
            "That sign-in was for another account.",
        ),
        (
            fixture!("ck-account-login-made-up/refused-sign_in_timeout.jsonl"),
            "sign_in_timeout",
            "The sign-in was not finished in time.",
        ),
        (
            fixture!("ck-account-login-made-up/refused-join_declined.jsonl"),
            "join_declined",
            "The request to join was declined.",
        ),
        (
            fixture!("ck-account-login-made-up/refused-enrollment_busy.jsonl"),
            "enrollment_busy",
            "This computer is already being added.",
        ),
        (
            fixture!("ck-account-login-made-up/refused-unsupported_method.jsonl"),
            "unsupported_method",
            "This way of signing in can't be used here.",
        ),
        (
            fixture!("ck-account-login-made-up/refused-vault_error.jsonl"),
            "vault_error",
            "The vault could not save this computer's key.",
        ),
        (
            fixture!("ck-account-login-made-up/refused-unknown-code.jsonl"),
            "something_new",
            "This computer couldn't be added.",
        ),
    ] {
        assert_eq!(
            events(recording).last(),
            Some(&Line::Event(Event::Refused(Refusal {
                code: code.into(),
                message: message.into(),
                retry_after: false,
                cooldown_s: None,
            })))
        );
    }
}

#[test]
fn only_named_temporary_refusals_without_a_delay_can_reuse_a_sign_in() {
    for (code, expected) in [
        ("connected_devices_unavailable", Some(Retry::Devices)),
        ("vault_error", Some(Retry::Vault)),
        ("enrollment_busy", Some(Retry::Connection)),
        ("transport_error", Some(Retry::Connection)),
        ("pair_reply_lost", Some(Retry::Connection)),
        ("pair_reply_unconfirmed", Some(Retry::Connection)),
        ("account_mismatch", None),
        ("temporarily_unavailable", None),
    ] {
        for delay in [None, Some(90)] {
            let mut value = serde_json::json!({"event": "refused", "code": code, "message": "No."});
            if let Some(delay) = delay {
                value["retry_after_s"] = delay.into();
            }
            let Line::Event(Event::Refused(refusal)) = line(value.to_string().as_bytes()) else {
                panic!("expected a refusal for {code}");
            };
            assert_eq!(
                refusal.retry(),
                if delay.is_none() { expected } else { None }
            );
        }
    }
}

#[test]
fn an_unknown_event_is_passed_over_and_a_broken_one_keeps_nothing() {
    assert_eq!(
        events(fixture!("ck-account-login-made-up/unknown-event.jsonl")),
        [
            Line::Unknown("progress".into()),
            link(),
            waits(Wait::SignIn),
            done()
        ]
    );
    for broken in [
        "",
        "running 1 test",
        r#"{"url":"https://account.cortexkit.io/secret"}"#,
        r#"{"event":"link","url":"https://account.cortexkit.io/secret"}"#,
        r#"{"event":"waiting","for":"rain"}"#,
        r#"{"event":"done"}"#,
        r#"{"event":"refused","code":"vault_error"}"#,
    ] {
        assert_eq!(line(broken.as_bytes()), Line::Unreadable, "{broken}");
    }
    assert_eq!(
        line(b"{\"event\":\"new\\nline #1 of 2\"}"),
        Line::Unknown("newline1of2".into()),
        "a name can't break a log line"
    );
}

#[test]
fn a_debug_print_never_shows_the_link_the_phrase_or_the_code() {
    let printed = format!(
        "{:?}",
        events(fixture!(
            "ck-account-login-made-up/done-after-approval.jsonl"
        ))
    );
    for hidden in ["example-token", "copper", "418207963551"] {
        assert!(!printed.contains(hidden), "{hidden} was printed: {printed}");
    }
}

#[test]
fn only_an_https_page_of_the_account_service_opens() {
    let opens = |url: &str| account_page(&Secret::new(url)).is_some();
    assert!(opens("https://account.cortexkit.io/v1/machine/enroll?a=b"));
    for other in [
        "http://account.cortexkit.io/v1/machine/enroll",
        "https://account.cortexkit.io.example.com/",
        "https://example.com/account.cortexkit.io",
        "https://account.cortexkit.io:8443/",
        "https://person@account.cortexkit.io/",
        "https://account.cortexkit.io@example.com/",
        "file:///etc/passwd",
        "javascript:alert(1)",
        "not an address",
        "",
    ] {
        assert!(!opens(other), "{other}");
    }
}

#[test]
fn the_status_and_its_exit_code_say_which_account_this_computer_is_in() {
    let not_in = fixture!("ck-account-login-made-up/status-not-in-an-account.json").as_bytes();
    let inside = fixture!("ck-account-login-made-up/status-in-an-account.json").as_bytes();
    let deleted = fixture!("ck-account-login-made-up/status-account-deleted.json").as_bytes();
    assert_eq!(status(Some(0), not_in), Some(Standing::NotIn));
    assert_eq!(status(Some(0), inside), Some(Standing::In(ACCOUNT.into())));
    assert_eq!(status(Some(5), deleted), Some(Standing::AccountDeleted));
}

#[test]
fn the_vaults_status_samples_name_saved_requests() {
    #[derive(Deserialize)]
    struct Sample {
        name: String,
        line: String,
        exit_code: i32,
    }
    let samples: Vec<Sample> =
        serde_json::from_str(fixture!("login-finish-v1/cases.json")).unwrap();
    let mut found = 0;
    for sample in samples
        .iter()
        .filter(|sample| sample.name.starts_with("status_"))
    {
        let (state, deadline) = match sample.name.as_str() {
            "status_none" => (None, None),
            "status_waiting" => (Some(JoinState::Waiting), Some(1_800_000_000_000)),
            "status_waiting_held" => (Some(JoinState::Waiting), None),
            "status_approved" => (Some(JoinState::Approved), None),
            "status_cancelled" => (Some(JoinState::Cancelled), None),
            "status_unknown" => (Some(JoinState::Unknown), None),
            other => panic!("a new status sample needs an expectation: {other}"),
        };
        let expected = state.map_or(Standing::NotIn, |state| {
            Standing::Joining(JoinRequest {
                state,
                account_id: "01K00000000000000000000F02".into(),
                by_itself_at_ms: deadline,
                reason: None,
            })
        });
        assert_eq!(
            status(Some(sample.exit_code), sample.line.as_bytes()),
            Some(expected),
            "{}",
            sample.name
        );
        found += 1;
    }
    assert_eq!(found, 6);
}

#[test]
fn saved_request_status_reports_only_the_current_refusal() {
    let message = "This computer couldn't check that the answer really came from CortexKit. If you're in a company network, try again from another one.";
    for (sample, state, deadline, has_reason) in [
        (
            fixture!("status-joining-refused-v1/approved-refused.json"),
            JoinState::Approved,
            None,
            true,
        ),
        (
            fixture!("status-joining-refused-v1/waiting-refused.json"),
            JoinState::Waiting,
            Some(1_800_172_800_000),
            true,
        ),
        (
            fixture!("status-joining-refused-v1/approved.json"),
            JoinState::Approved,
            None,
            false,
        ),
    ] {
        assert_eq!(
            status(Some(0), sample.as_bytes()),
            Some(Standing::Joining(JoinRequest {
                state,
                account_id: "01ARZ3NDEKTSV4RRFFQ69G5FAV".into(),
                by_itself_at_ms: deadline,
                reason: has_reason.then(|| JoinReason {
                    code: "account_key_unproven".into(),
                    message: message.into(),
                }),
            }))
        );
    }
}

#[test]
fn an_incomplete_or_malformed_reason_does_not_hide_the_join_request() {
    for fields in [
        r#", "message":"A reason.""#,
        r#", "causes":[{"code":"a_code","group":"other"}]"#,
        r#", "causes":{}, "message":"A reason.""#,
        r#", "causes":[], "message":"A reason.""#,
        r#", "causes":[{"code":"a_code"}], "message":"A reason.""#,
        r#", "causes":[{"code":1,"group":"other"}], "message":"A reason.""#,
        r#", "causes":[{"code":"a_code","group":"other"},{"code":"second","group":"other"}], "message":"A reason.""#,
        r#", "causes":[{"code":"a_code","group":"other"}], "message":null"#,
        r#", "causes":[{"code":"a_code","group":"other"}], "message":"   ""#,
    ] {
        let answer = format!(
            r#"{{"signed_in":false,"joining":{{"account_id":"acct","state":"approved"{fields}}}}}"#
        );
        assert_eq!(
            status(Some(0), answer.as_bytes()),
            Some(Standing::Joining(JoinRequest {
                state: JoinState::Approved,
                account_id: "acct".into(),
                by_itself_at_ms: None,
                reason: None,
            })),
            "{fields}"
        );
    }
}

#[test]
fn a_future_joining_state_is_unknown_but_an_unreadable_request_is_skipped() {
    let answer = br#"{"signed_in":false,"joining":{"account_id":"acct","state":"a_future_state"}}"#;
    assert_eq!(
        status(Some(0), answer),
        Some(Standing::Joining(JoinRequest {
            account_id: "acct".into(),
            state: JoinState::Unknown,
            by_itself_at_ms: None,
            reason: None,
        }))
    );
    for joining in [
        "null",
        "[]",
        r#""secret-input""#,
        r#"{"state":"waiting"}"#,
        r#"{"state":"waiting","account_id":"secret-input","by_itself_at_ms":"later"}"#,
    ] {
        let answer = format!(r#"{{"signed_in":false,"joining":{joining}}}"#);
        let log = crate::log::capture(|| {
            assert_eq!(status(Some(0), answer.as_bytes()), Some(Standing::NotIn));
        })
        .join("\n");
        assert!(log.contains("skipped an unreadable joining request"));
        assert!(!log.contains("secret-input"));
    }
}

/// "Unknown" must never turn into "in no account": the page would then
/// offer to add a computer that is in one.
#[test]
fn a_status_that_failed_or_cannot_be_read_is_unknown() {
    let not_in = fixture!("ck-account-login-made-up/status-not-in-an-account.json");
    let inside = fixture!("ck-account-login-made-up/status-in-an-account.json");
    let removed = fixture!("ck-account-login-made-up/status-removed.json");
    for (exit, stdout) in [
        (Some(1), removed),
        (Some(0), removed),
        (
            Some(1),
            fixture!("ck-account-login-made-up/status-unreachable.json"),
        ),
        (Some(1), not_in),
        (None, not_in),
        (Some(2), ""),
        (Some(0), ""),
        (Some(0), "{}"),
        (Some(5), ""),
        (Some(5), inside),
        (Some(0), r#"{"signed_in":true,"account_id":null}"#),
        (Some(0), r#"{"signed_in":true,"account_id":""}"#),
        (Some(0), r#"{"signed_in":"no"}"#),
    ] {
        assert_eq!(status(exit, stdout.as_bytes()), None, "{exit:?} {stdout}");
    }
}

#[test]
fn only_a_confirmed_revocation_allows_replacing_a_key() {
    let removed = serde_json::json!({"signed_in":true,"reachable":true,"account_id":ACCOUNT,
        "computer":{"revoked":true},"error":{"code":"machine_revoked"}});
    let read = |exit, v: &serde_json::Value| status(Some(exit), &serde_json::to_vec(v).unwrap());
    assert_eq!(read(1, &removed), Some(Standing::Removed(ACCOUNT.into())));
    assert_eq!(read(0, &removed), None);
    for (field, wrong) in [
        ("/computer/revoked", serde_json::json!(false)),
        ("/reachable", serde_json::json!(false)),
        ("/signed_in", serde_json::json!(false)),
        ("/error/code", serde_json::json!("machine_not_found")),
        ("/account_id", serde_json::json!("")),
    ] {
        let mut reply = removed.clone();
        *reply.pointer_mut(field).unwrap() = wrong;
        assert_eq!(read(1, &reply), None, "{field}");
    }
}

#[test]
fn connected_devices_reports_deletion_only_for_the_account_that_was_checked() {
    let rows: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/account-read-v1/cases.json"
    ))
    .unwrap();
    let rows = rows["cases"].as_array().unwrap();
    assert_eq!(rows.len(), 4);
    let id = rows[0]["reply"]["account_id"].as_str().unwrap();
    for row in rows {
        let case = row["name"].as_str().unwrap();
        let reply = || match row.get("error") {
            Some(error) => Err(subc_client_rs::CallError::Module(
                serde_json::from_value(error.clone()).unwrap(),
            )),
            None => Ok(serde_json::to_vec(&row["reply"]).unwrap()),
        };
        let expected = match case {
            "in_an_account" => Some(Standing::In(id.into())),
            "in_no_account" => Some(Standing::NeedsPairing(id.into())),
            "its_account_was_deleted" => Some(Standing::AccountDeleted),
            "the_sign_in_cannot_be_read" => None,
            _ => panic!("unknown case: {case}"),
        };
        assert_eq!(connected(id.into(), reply()), expected, "{case}");
        if case == "its_account_was_deleted" {
            assert_eq!(
                connected(ACCOUNT.into(), reply()),
                Some(Standing::DifferentAccounts)
            );
        }
    }
    let missing = subc_protocol::ErrorBody::new("account_deleted", "test");
    assert_eq!(
        connected(id.into(), Err(subc_client_rs::CallError::Module(missing))),
        None
    );
}

#[test]
fn a_missing_pairing_is_not_a_failed_status_check() {
    let read = |code| {
        connected(
            ACCOUNT.into(),
            Err(subc_client_rs::CallError::Module(
                subc_protocol::ErrorBody::new(code, "test"),
            )),
        )
    };
    assert_eq!(
        read("not_enrolled"),
        Some(Standing::NeedsPairing(ACCOUNT.into()))
    );
    for code in [
        "fed_not_ready",
        "credential_invalid",
        "module_unavailable",
        "unknown",
    ] {
        assert_eq!(read(code), None);
    }
    assert_eq!(
        connected(ACCOUNT.into(), Ok(br#"{"account_id":"other"}"#.to_vec())),
        Some(Standing::DifferentAccounts)
    );
    assert_eq!(
        connected(ACCOUNT.into(), Ok(br#"{"account_id":""}"#.to_vec())),
        None
    );
}

#[test]
fn the_arguments_are_the_ones_the_help_names() {
    assert_eq!(
        login_args(Method::Passkey, ACCOUNT).join(" "),
        "account login --pair --json --method passkey --account acct-example-0001"
    );
    assert_eq!(status_args().join(" "), "account status --json");
    assert_eq!(methods_args(), ["account", "login", "--methods"]);
    assert_eq!(
        login_args(Method::Email, ACCOUNT).join(" "),
        "account login --pair --json --method email --account acct-example-0001"
    );
    assert_eq!(
        signed_in_args(Some(Method::Email)).join(" "),
        "account login --pair --json --signed-in --method email"
    );
    assert_eq!(
        resume_args(ACCOUNT).join(" "),
        "account login --pair --json --resume --account acct-example-0001"
    );
    assert_eq!(
        signed_in_args(Some(Method::Apple)).join(" "),
        "account login --pair --json --signed-in --method apple"
    );
    assert_eq!(
        signed_in_args(None).join(" "),
        "account login --pair --json --signed-in"
    );
}

#[test]
fn the_apps_own_sign_in_is_one_line_that_no_debug_print_shows() {
    let line = signed_in_line(ACCOUNT, "example-jwt", "example \"context\"\n").unwrap();
    assert_eq!(
        std::str::from_utf8(line.as_bytes()).unwrap(),
        concat!(
            r#"{"account":"acct-example-0001","account_jwt":"example-jwt","#,
            r#""signin_context":"example \"context\"\n"}"#,
            "\n"
        )
    );
    assert_eq!(format!("{line:?}"), "StdinLine(<redacted>)");
}
#[test]
fn setup_status_reads_the_recorded_added_not_used_marker() {
    let status = include_bytes!(
        "../../../../fixtures/login-pair-new-computer-v1.1-pretag/status-before-continue.jsonl"
    );
    assert_eq!(
        super::added_not_used(Some(0), status),
        Some(super::AddedNotUsed {
            by: Some("home-server".into()),
            by_fingerprint: Some("66be3652a1b2c3d4e5f60718293a4b5c".into()),
            at_ms: Some(1798740605000),
        })
    );
    assert_eq!(super::added_not_used(Some(1), status), None);
}

#[test]
fn setup_status_accepts_missing_approval_details_beside_joining() {
    let status = br#"{"signed_in":true,"account_id":"acct","joining":{"state":"waiting"},"added_not_used":{"by":null,"at_ms":null}}"#;
    assert_eq!(
        super::added_not_used(Some(0), status),
        Some(super::AddedNotUsed {
            by: None,
            by_fingerprint: None,
            at_ms: None,
        })
    );
    for fields in ["", ",\"added_not_used\":null", ",\"added_not_used\":[]"] {
        let status = format!(r#"{{"signed_in":true,"account_id":"acct"{fields}}}"#);
        assert_eq!(super::added_not_used(Some(0), status.as_bytes()), None);
    }
}
