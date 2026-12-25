use subc_protocol::{BindIdentity, ErrorBody, RouteTarget};

use super::*;
use crate::wire::Reach;

const BARE_TRUE: &[u8] = br#"{
    "eligible":true,"checked_at_ms":1000,"valid_until_ms":661000,
    "account_ref":"cafe1234beef5678"
}"#;
const SENTINEL: &str = "cafe1234beef5678";

#[tokio::test]
async fn sends_one_empty_local_request_and_decodes_its_original_bytes() {
    let mut sends = 0;
    let reply = read_with(async |(target, identity, body)| {
        sends += 1;
        assert_eq!(
            target,
            RouteTarget::ManagementSurface {
                module_id: "motor".into()
            }
        );
        assert_eq!(
            identity,
            BindIdentity::new(
                "alfonso-desktop",
                format!("alfonso-desktop-{}", std::process::id())
            )
        );
        assert_eq!(
            body,
            br#"{"method":"remote_builds.eligibility","params":{}}"#
        );
        Ok(BARE_TRUE.to_vec())
    })
    .await
    .unwrap();
    assert_eq!(sends, 1);
    assert_eq!(Op::RemoteBuildsEligibility.reach(), Reach::ThisComputer);
    assert_eq!(Op::RemoteBuildsEligibility.far_module(), None);
    assert!(matches!(reply.at(1000), Status::Positive(_)));

    let result = read_with(async |_| {
        Ok(br#"{"eligible":false,"eligible":true,"checked_at_ms":1000,
            "valid_until_ms":661000,"account_ref":"0011223344556677"}"#
            .to_vec())
    })
    .await;
    assert_eq!(result, Err(Failure::Malformed));
}

#[test]
fn the_wall_interval_includes_the_check_but_not_its_expiry() {
    let reply = decode_reply(BARE_TRUE).unwrap();
    let Status::Positive(check) = reply.at(1000) else {
        panic!("the check must be positive at its start");
    };
    assert_eq!(check.checked_at_ms(), 1000);
    assert_eq!(check.valid_until_ms(), 661_000);
    assert_eq!(reply.at(999), Status::Unusable);
    assert_eq!(reply.at(660_999), Status::Positive(check));
    assert_eq!(reply.at(661_000), Status::Unusable);
    assert_eq!(reply.at(661_001), Status::Unusable);
}

fn reply(eligible: &str, checked: &str, until: &str, account: &str) -> Result<Reply, Failure> {
    decode_reply(
        format!(
            r#"{{"eligible":{eligible},"checked_at_ms":{checked},
        "valid_until_ms":{until},"account_ref":{account}}}"#
        )
        .as_bytes(),
    )
}

#[test]
fn false_and_null_are_authoritative_regardless_of_dates() {
    for (eligible, expected) in [("false", Status::Negative), ("null", Status::Unknown)] {
        for (start, end) in [("1000", "661000"), ("0", "660000"), ("0", "0")] {
            for account in ["null", r#""aabbccddeeff1234""#] {
                let answer = reply(eligible, start, end, account).unwrap();
                assert_eq!(answer.at(999), expected);
                assert_eq!(answer.at(1000), expected);
                assert_eq!(answer.at(661_001), expected);
            }
        }
    }
}

#[test]
fn true_needs_a_reference_a_nonzero_check_and_exactly_eleven_minutes() {
    assert_eq!(
        reply("true", "1000", "661000", "null").unwrap().at(1000),
        Status::Unusable
    );
    let account = r#""aabbccddeeff1234""#;
    let zero = reply("true", "0", "660000", account).unwrap();
    assert_eq!(zero.at(0), Status::Unusable);
    assert_eq!(zero.at(1000), Status::Unusable);
    for deadline in ["660999", "661001", "999"] {
        assert_eq!(
            reply("true", "1000", deadline, account).unwrap().at(1000),
            Status::Unusable
        );
    }
}

#[test]
fn timestamps_are_bounded_integer_tokens_in_both_fields() {
    let account = r#""aabbccddeeff1234""#;
    let at_limit = reply("true", "9007199254080991", "9007199254740991", account).unwrap();
    assert!(matches!(
        at_limit.at(9_007_199_254_740_990),
        Status::Positive(_)
    ));
    assert_eq!(at_limit.at(9_007_199_254_740_991), Status::Unusable);
    for bad in [
        "9007199254740992",
        "18446744073709551616",
        "-1",
        "1000.0",
        "1e3",
        "1E+3",
        "null",
        r#""1000""#,
    ] {
        assert_eq!(
            reply("true", bad, "661000", account),
            Err(Failure::Malformed),
            "checked_at_ms: {bad}"
        );
        assert_eq!(
            reply("true", "1000", bad, account),
            Err(Failure::Malformed),
            "valid_until_ms: {bad}"
        );
    }
}

#[test]
fn a_missing_member_wrapped_body_or_non_object_is_malformed() {
    let invalid = [
        "{}",
        r#"{"checked_at_ms":1000,"valid_until_ms":661000,"account_ref":null}"#,
        r#"{"eligible":null,"valid_until_ms":661000,"account_ref":null}"#,
        r#"{"eligible":null,"checked_at_ms":1000,"account_ref":null}"#,
        r#"{"eligible":null,"checked_at_ms":1000,"valid_until_ms":661000}"#,
        r#"{"result":{"eligible":true,"checked_at_ms":1000,"valid_until_ms":661000,"account_ref":"0011223344556677"}}"#,
        r#"[true,1000,661000,"0011223344556677"]"#,
        "true",
        "null",
        "",
        "{",
        "{} {}",
    ];
    for body in invalid {
        assert_eq!(
            decode_reply(body.as_bytes()),
            Err(Failure::Malformed),
            "{body}"
        );
    }
}

#[test]
fn rejects_duplicates_of_every_named_field_but_ignores_extras() {
    let bare =
        r#"{"eligible":null,"checked_at_ms":1000,"valid_until_ms":661000,"account_ref":null"#;
    for extra in [
        r#""eligible":false"#,
        r#""checked_at_ms":1000"#,
        r#""valid_until_ms":661000"#,
        r#""account_ref":null"#,
    ] {
        assert_eq!(
            decode_reply(format!("{bare},{extra}}}").as_bytes()),
            Err(Failure::Malformed),
            "{extra}"
        );
    }
    assert_eq!(
        decode_reply(
            br#" {"unrelated":[1,null,{}],"eligible":true,"checked_at_ms":1000,
            "valid_until_ms":661000,"account_ref":"cafe1234beef5678","unrelated":false}"#
        ),
        decode_reply(BARE_TRUE),
    );
}

#[test]
fn rejects_invalid_references_and_non_boolean_eligibility() {
    for bad in [
        r#""aabbccddeeff123""#,
        r#""aabbccddeeff12345""#,
        r#""AAbbccddeeff1234""#,
        r#""zaabccddeeff1234""#,
        r#""éabbccddeeff123""#,
        "42",
        "[]",
    ] {
        for eligible in ["true", "false", "null"] {
            assert_eq!(
                reply(eligible, "1000", "661000", bad),
                Err(Failure::Malformed)
            );
        }
    }
    for bad in [r#""true""#, "1", "{}", "[]"] {
        assert_eq!(
            reply(bad, "1000", "661000", "null"),
            Err(Failure::Malformed)
        );
    }
}

#[test]
fn account_binding_can_be_compared_without_revealing_it_in_debug() {
    let original = decode_reply(BARE_TRUE).unwrap();
    let renewed = reply("true", "1100", "661100", &format!(r#""{SENTINEL}""#)).unwrap();
    let replaced = reply("true", "1100", "661100", r#""aabbccddeeff1234""#).unwrap();
    let (Status::Positive(a), Status::Positive(b), Status::Positive(c)) =
        (original.at(1100), renewed.at(1100), replaced.at(1100))
    else {
        panic!("expected three positive checks");
    };
    assert!(a.same_account(&b));
    assert!(!b.same_account(&c));
    let debug = format!("{original:#?} {:?} {a:?}", Status::Positive(a));
    assert!(!debug.contains(SENTINEL));
    assert!(!debug.contains("account_ref"));
}

#[tokio::test]
async fn decoder_and_transport_failures_do_not_quote_the_reply() {
    let invalid = format!(
        r#"{{"eligible":"{SENTINEL}","checked_at_ms":1000,
        "valid_until_ms":661000,"account_ref":"{SENTINEL}"}}"#
    );
    let malformed = decode_reply(invalid.as_bytes()).unwrap_err();
    let refused = read_with(async |_| {
        Err(CallError::Module(ErrorBody {
            code: "not_admitted".into(),
            message: SENTINEL.into(),
            detail: Some(serde_json::json!({"account_ref": SENTINEL})),
        }))
    })
    .await
    .unwrap_err();
    // An ambiguous lost reply is not necessarily a timeout, even if its
    // diagnostic mentions one. Only the client's typed deadline counts.
    let unreachable = read_with(async |_| {
        Err(CallError::OutcomeUnknown(
            format!("timed out: {SENTINEL}").into(),
        ))
    })
    .await
    .unwrap_err();
    assert_eq!(malformed, Failure::Malformed);
    assert_eq!(refused, Failure::Refused);
    assert_eq!(unreachable, Failure::Unreachable);
    for failure in [malformed, refused, unreachable, Failure::Timeout] {
        let error = &failure as &dyn std::error::Error;
        assert!(!format!("{error:?} {error}").contains(SENTINEL));
        assert!(error.source().is_none());
    }
}
