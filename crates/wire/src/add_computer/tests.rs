use super::*;
use crate::setup::{self, AddComputerWay, state::SetupState};

#[test]
fn account_recordings_are_read_by_the_command_that_wrote_them() {
    for (folder, sign_in) in [
        ("login-pair-new-computer-v1", false),
        ("login-pair-new-computer-v1.1-pretag", false),
        ("login-pair-sign-in-json-v1", true),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures")
            .join(folder);
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|ext| ext != "jsonl") {
                continue;
            }
            let name = path.file_name().unwrap().to_str().unwrap();
            if name == "methods.jsonl" {
                let content = std::fs::read_to_string(&path).unwrap();
                assert_eq!(
                    crate::account_login::email_offered(Some(0), content.as_bytes()),
                    Some(true)
                );
                continue;
            }
            let content = std::fs::read_to_string(&path).unwrap();
            if name == "status-before-continue.jsonl" {
                assert!(
                    crate::account_login::added_not_used(Some(0), content.as_bytes()).is_some()
                );
                continue;
            }
            for (index, line) in content.lines().enumerate() {
                let bytes = line.as_bytes();
                let read = if sign_in {
                    matches!(sign_in_line(bytes), Line::Event(_))
                } else if name.starts_with("continue-pressed") {
                    matches!(accept_line(bytes), Line::Event(_))
                } else {
                    matches!(add_line(bytes), Line::Event(_))
                };
                assert!(read, "{name}: line {} was not read", index + 1);
            }
        }
    }
    assert!(matches!(
        leave_line(br#"{"event":"confirm"}"#),
        Line::Event(Leave::Confirm(_))
    ));
    assert!(matches!(
        leave_line(br#"{"event":"done","left":"01K00000000000000000000080"}"#),
        Line::Event(Leave::Done(_))
    ));
    assert!(matches!(
        leave_line(
            br#"{"event":"refused","code":"leave_incomplete","message":"Try again to finish it."}"#
        ),
        Line::Event(Leave::Refused(_))
    ));
}

#[test]
fn earlier_work_recordings_decode_the_question_and_both_outcomes() {
    for (sample, stays) in [
        (
            fixture!("login-pair-earlier-work-v1-pretag/it-comes-along.jsonl"),
            false,
        ),
        (
            fixture!("login-pair-earlier-work-v1-pretag/it-stays-apart.jsonl"),
            true,
        ),
    ] {
        let mut lines = sample.lines().map(|line| accept_line(line.as_bytes()));
        assert_eq!(
            lines.next(),
            Some(Line::Event(Accept::Accepted { asks: true }))
        );
        assert_eq!(lines.next(), Some(Line::Event(Accept::ConfirmEarlierWork)));
        assert!(
            matches!(lines.next(), Some(Line::Event(Accept::Done { work_stays_apart, membership }))
            if work_stays_apart == stays && membership.works_with.len() == 2)
        );
        assert_eq!(lines.next(), None);
    }
}

#[test]
fn earlier_work_members_are_optional_and_strictly_typed_in_both_streams() {
    assert_eq!(
        accept_line(br#"{"event":"accepted","asks":"yes"}"#),
        Line::Event(Accept::Accepted { asks: false }),
    );
    assert_eq!(
        join_line(br#"{"event":"accepted","schema":"ck.setup.join/v1","asks":"yes"}"#),
        Line::Event(Join::Accepted { asks: false }),
    );
    assert_eq!(
        accept_line(br#"{"event":"confirm","for":"something"}"#),
        Line::Unknown
    );
    assert_eq!(
        join_line(br#"{"event":"confirm","schema":"ck.setup.join/v1","for":"something"}"#),
        Line::Unknown
    );
    assert_eq!(
        join_line(br#"{"event":"confirm","schema":"ck.setup.join/v1","for":"earlier_work"}"#),
        Line::Event(Join::ConfirmEarlierWork)
    );
    let done = br#"{"event":"done","schema":"ck.setup.join/v1","account":"x","accepted":true,"works_with":[],"hub":{"state":"this_computer"},"work_stays_apart":null}"#;
    assert!(matches!(
        accept_line(done),
        Line::Event(Accept::Done {
            work_stays_apart: false,
            ..
        })
    ));
    assert!(matches!(join_line(done), Line::Event(Join::Done(done)) if !done.work_stays_apart));
}

#[test]
fn fingerprints_are_optional_and_invalid_values_are_ignored() {
    for (value, expected) in [
        (
            "\"66BE3652000000000000000000000000\"",
            Some("66be3652000000000000000000000000"),
        ),
        ("\"not-hex\"", None),
        ("false", None),
        ("null", None),
    ] {
        let json = format!(
            r#"{{"event":"done","account":"x","by":"box","by_fingerprint":{value},"works_with":[{{"name":"box","connected":true,"fingerprint":{value}}}],"accepted":false}}"#
        );
        let Line::Event(Add::Done(done)) = add_line(json.as_bytes()) else {
            panic!("expected done")
        };
        assert_eq!(done.by_fingerprint.as_deref(), expected);
        assert_eq!(
            done.membership.works_with[0].fingerprint.as_deref(),
            expected
        );
        let waiting =
            format!(r#"{{"event":"waiting","for":"device","by":"box","by_fingerprint":{value}}}"#);
        assert!(
            matches!(add_line(waiting.as_bytes()), Line::Event(Add::Waiting { by_fingerprint, .. }) if by_fingerprint.as_deref() == expected)
        );
    }
}

#[test]
fn a_code_and_unknown_members_do_not_escape_through_debug_or_errors() {
    let digits = "012345678901";
    let qr = "https://example.test/made-up-code";
    let valid = format!(
        r#"{{"event":"add","digits":"{digits}","qr":"{qr}","expires_at_ms":999,"sensitive":true,"schema":99,"extra":{{"digits":"{digits}"}}}}"#
    );
    let invalid = valid.replace("999", "{}");
    let unknown = valid.replace("\"event\":\"add\"", "\"event\":\"future\"");

    let line = add_line(valid.as_bytes());
    assert!(
        matches!(line, Line::Event(Add::Code(ref code)) if code.digits.expose() == digits && code.qr.expose() == qr)
    );
    for read in [
        line,
        add_line(invalid.as_bytes()),
        add_line(unknown.as_bytes()),
    ] {
        let debug = format!("{read:?}");
        assert!(!debug.contains(digits));
        assert!(!debug.contains(qr));
    }
    assert_eq!(add_line(invalid.as_bytes()), Line::Unreadable);
    assert_eq!(add_line(unknown.as_bytes()), Line::Unknown);
}

#[test]
fn the_browser_only_gets_the_one_use_loopback_address() {
    let link = br#"{"event":"link","url":"https://account.cortexkit.io/login/start#SAMPLE","open":"http://127.0.0.1:49731/open/SAMPLE","comparison_phrase":"0123-4567-89ab"}"#;
    let Line::Event(SignIn::Link(link)) = sign_in_line(link) else {
        panic!("expected a loopback link");
    };
    assert_eq!(
        link.browser_page(),
        Some("http://127.0.0.1:49731/open/SAMPLE")
    );
    assert_eq!(
        sign_in_line(br#"{"event":"link","url":"https://account.cortexkit.io/login/start#SAMPLE","comparison_phrase":"0123-4567-89ab"}"#),
        Line::Unreadable,
    );
    assert_eq!(
        sign_in_line(br#"{"event":"link","open":"http://127.0.0.1:49731@elsewhere.test/","comparison_phrase":"0123-4567-89ab"}"#),
        Line::Unreadable,
    );
}

#[test]
fn setup_stream_offers_a_way_only_where_the_parts_work() {
    for (sample, expected) in [
        (
            fixture!("setup-add-computer-v1-pretag/stream/add-computer-code.jsonl"),
            Some(AddComputerWay::Code),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/stream/add-computer-sign-in.jsonl"),
            Some(AddComputerWay::SignIn),
        ),
        (
            fixture!("setup-add-computer-v1-pretag/stream/add-computer-part-failed.jsonl"),
            None,
        ),
    ] {
        let mut state = SetupState::default();
        for text in sample.lines() {
            let line = setup::decode_line(text.as_bytes());
            assert!(line.is_ok());
            state.apply(line);
        }
        assert_eq!(state.add_computer, expected);
        assert!(!state.running());
    }
}

#[test]
fn an_unrecognized_setup_way_does_not_change_the_setup_stream() {
    let future = br#"{"schema":"ck.setup.event/v1","seq":1,"type":"add_computer","way":"future","extra":true}"#;
    let mut state = SetupState::default();
    let line = setup::decode_line(future);
    assert!(line.is_ok());
    assert!(!state.apply(line));
    assert!(state.add_computer.is_none());
}

#[test]
fn the_join_recordings_distinguish_the_hub_results() {
    for (sample, expected) in [
        (
            fixture!("setup-add-computer-v1-pretag/this-computer.jsonl"),
            HubState::ThisComputer,
        ),
        (
            fixture!("setup-add-computer-v1-pretag/shared.jsonl"),
            HubState::Shared,
        ),
        (
            fixture!("ck-setup-join-v1.1-pretag/same-name.jsonl"),
            HubState::Shared,
        ),
        (
            fixture!("setup-add-computer-v1-pretag/later.jsonl"),
            HubState::Later,
        ),
        (
            fixture!("setup-add-computer-v1-pretag/question.jsonl"),
            HubState::Question,
        ),
        (
            fixture!("setup-add-computer-v1-pretag/failed.jsonl"),
            HubState::Failed,
        ),
    ] {
        let mut lines = sample.lines().map(|line| join_line(line.as_bytes()));
        assert_eq!(
            lines.next(),
            Some(Line::Event(Join::Accepted { asks: false }))
        );
        let Some(Line::Event(Join::Done(done))) = lines.next_back() else {
            panic!("expected a final join event");
        };
        assert_eq!(done.hub.state, expected);
    }
    for (sample, expected) in [
        (
            fixture!("setup-add-computer-v1-pretag/not-in-account.jsonl"),
            "not_in_account",
        ),
        (
            fixture!("setup-add-computer-v1-pretag/setup-running.jsonl"),
            "setup_running",
        ),
        (
            fixture!("setup-add-computer-v1-pretag/old-account.jsonl"),
            "account_update_required",
        ),
    ] {
        assert!(
            matches!(join_line(sample.trim().as_bytes()), Line::Event(Join::Refused(refused)) if refused.code == expected)
        );
    }
    assert_eq!(
        join_line(br#"{"schema":"ck.setup.join/v2","event":"accepted"}"#),
        Line::Unknown,
    );
}
