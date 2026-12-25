use serde_json::json;
use subc_protocol::ErrorBody;

use super::*;
use crate::autonomy_level::{ALWAYS_WAIT, Change, Draft, Level};

/// A synthetic reply with ordinary rows and optional members. Pass the
/// autonomy members as bytes so even duplicate keys reach the real decoder.
fn reply(revision: &str, members: &str) -> Vec<u8> {
    format!(
        r#"{{"result":{{"persona":{{"id":"example","version":"1"}},
        "capabilities":[],"flows":[],"skills":[{{"id":"example","title":"Example",
        "need":"optional","checked":true,"locked":false,"delivery":"direct","deliveries":["direct"]}}],
        "options":[{{"id":"reply_style","title":"Reply style","default":"short","value":"short",
        "values":[{{"id":"short","title":"Short"}}]}}],
        "other":{{"capabilities":[],"flows":[],"skills":[]}}{revision}{members}}}}}"#
    ).into_bytes()
}

const REVISION_ZERO: &str = r#", "revision":0"#;
const SUPPORT: &str = r#", "supportsAutonomyLevel":true"#;

#[test]
fn an_inherited_revision_zero_can_stage_a_literal_zero_but_touching_nothing_cannot() {
    let read = configuration(&reply(REVISION_ZERO, SUPPORT)).unwrap();
    assert_eq!(read.autonomy, Autonomy::Inherited);
    assert_eq!(Draft::Untouched.change(), None);
    assert_eq!(Draft::Text("".into()).change(), None);
    let draft = Draft::Text(ALWAYS_WAIT.to_string());
    let request = configure_autonomy(
        "example",
        draft.change().unwrap(),
        read.revision.unwrap(),
        "first",
    );
    assert_eq!(request.op(), Op::CoreAgentConfigure);
    assert_eq!(request.op().name(), "agent.configure");
    assert_eq!(
        request.params(),
        &json!({
            "agentId":"example", "expectedRevision":0, "requestKey":"first",
            "changes":[{"kind":"autonomy","level":0.0}],
        })
    );
    let clear = configure_autonomy("example", Draft::Inherit.change().unwrap(), 0, "clear");
    assert_eq!(
        clear.params(),
        &json!({
            "agentId":"example", "expectedRevision":0, "requestKey":"clear",
            "changes":[{"kind":"autonomy","level":null}],
        })
    );
}

#[test]
fn supported_read_and_change_preserve_the_exact_number() {
    let precise = 0.3723456789012345_f64;
    assert_ne!(f64::from(precise as f32), precise);
    for (number, token) in [
        (0.0, "0"),
        (1.0, "1"),
        (0.372, "0.372"),
        (0.4, "0.4"),
        (0.9, "0.9"),
        (precise, "0.3723456789012345"),
        (0.372, "372e-3"),
        (1.0, "10e-1"),
        (0.0, "-0"),
        (f64::from_bits(1), "5e-324"),
    ] {
        let read = configuration(&reply(
            REVISION_ZERO,
            &format!(r#"{SUPPORT},"autonomyLevel":{token}"#),
        ))
        .unwrap();
        let Autonomy::Override(level) = read.autonomy else {
            panic!("not an override: {token}")
        };
        assert_eq!(level.get(), number, "{token}");
        let request =
            configure_autonomy("example", Change::Set(level), read.revision.unwrap(), "set");
        let changes = &request.params()["changes"];
        assert_eq!(
            changes,
            &json!([{"kind":"autonomy","level":number}]),
            "{token}"
        );
        let body = changes[0]["level"].to_string();
        assert_eq!(
            body.parse::<f64>().unwrap().to_bits(),
            level.get().to_bits(),
            "{token}"
        );
    }
}

#[test]
fn malformed_autonomy_replaces_a_supported_read_without_losing_ordinary_rows() {
    let good = reply(
        REVISION_ZERO,
        &format!(r#"{SUPPORT},"autonomyLevel":0.372"#),
    );
    for members in [
        "",
        r#", "autonomyLevel":0.372"#,
        r#", "supportsAutonomyLevel":false"#,
        r#", "supportsAutonomyLevel":null"#,
        r#", "supportsAutonomyLevel":"true""#,
        r#", "supportsAutonomyLevel":1"#,
        r#", "supportsAutonomyLevel":[]"#,
        r#", "supportsAutonomyLevel":{}"#,
        r#", "supportsAutonomyLevel":true, "supportsAutonomyLevel":true"#,
        r#", "supportsAutonomyLevel":false, "supportsAutonomyLevel":true"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":null"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":"0.372""#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":true"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":[]"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":{}"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":0, "autonomyLevel":0"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":null, "autonomyLevel":0.372"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":1e500"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":-1e500"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":1e-500"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":-1e-500"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":-0.01"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":1.01"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":1.00000000000000001"#,
        r#", "supportsAutonomyLevel":true, "autonomyLevel":100000000000000001e-17"#,
    ] {
        let mut held = configuration(&good).unwrap();
        assert_eq!(
            held.autonomy,
            Autonomy::Override(Level::new(0.372).unwrap())
        );
        assert_eq!(held.listed.skills.len(), 1);
        assert_eq!(held.options.as_ref().unwrap().len(), 1);
        let mut expected = held.clone();
        expected.autonomy = Autonomy::Unavailable;
        held = configuration(&reply(REVISION_ZERO, members))
            .unwrap_or_else(|error| panic!("{members}: {error}"));
        assert_eq!(held, expected, "{members}");
    }
}

#[test]
fn support_does_not_make_a_preview_actionable_or_repair_a_broken_answer() {
    let no_revision = configuration(&reply("", SUPPORT)).unwrap();
    assert_eq!(no_revision.autonomy, Autonomy::Unavailable);
    let preview = preview_reply("example", Ok(reply(REVISION_ZERO, SUPPORT))).unwrap();
    assert_eq!(preview.autonomy, Autonomy::Unavailable);
    assert_eq!(preview.listed, no_revision.listed);
    assert_eq!(preview.options, no_revision.options);

    for revision in [
        r#", "revision":"0""#,
        r#", "revision":0,"revision":1"#,
        r#", "revision":-1"#,
    ] {
        let error = configuration(&reply(revision, SUPPORT));
        assert_eq!(
            error,
            Err("The answer about what it is made of couldn’t be read.".into())
        );
    }
    for body in [
        b"{}".as_slice(),
        b"{\"result\":null}",
        &reply(REVISION_ZERO, ","),
    ] {
        assert!(configuration(body).is_err());
    }
}

#[test]
fn a_configure_refusal_does_not_log_its_request() {
    let key = "distinctive-request-key-451";
    let level = "0.3723456789012345";
    let detail =
        json!({"currentRevision":6,"requestKey":key,"changes":[{"kind":"autonomy","level":level}]});
    let message = format!("refused {key}: {level}");
    let lines = crate::log::capture(|| {
        let body = json!({"code":"configuration_changed","message":message,"detail":detail});
        let mut frame = ErrorBody::new("configuration_changed", message);
        frame.detail = Some(detail);
        for reply in [
            Ok(serde_json::to_vec(&body).unwrap()),
            Err(CallError::Module(frame)),
        ] {
            assert_eq!(configure_reply(reply), Err(Refused::Changed(Some(6))));
        }
        // Even a supposed code can be user data when it isn't recognized.
        let unrecognized = ErrorBody::new(key, "bad request");
        assert_eq!(
            configure_reply(Err(CallError::Module(unrecognized))),
            Err(Refused::Other)
        );
    });
    assert_eq!(lines.len(), 3, "{lines:?}");
    assert!(
        lines[0].contains("agent.configure refused (reply body): reason=configuration_changed")
    );
    assert!(
        lines[1].contains("agent.configure refused (module error): reason=configuration_changed")
    );
    assert!(lines[2].contains("agent.configure refused (module error): reason=unrecognized"));
    for line in lines {
        assert!(
            !line.contains(key) && !line.contains(level),
            "refusal logged the request: {line}"
        );
    }
}

/// Prefrontal's preliminary recording of its agent configuration calls,
/// replayed by hand.
mod replay;
