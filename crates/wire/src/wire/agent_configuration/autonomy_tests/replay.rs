//! Prefrontal's preliminary recording of agent configuration v1.13, made
//! before the support flag was added, replayed by hand through the app’s
//! readers and its request to change the level. The recording is not part of this
//! repository and no committed test reads it: a copy of its `samples.json`,
//! kept outside the repository's ignored folders, is named by
//! `AGENT_CONFIGURATION_RECORDING`:
//!
//! `AGENT_CONFIGURATION_RECORDING=<copy> cargo test -p alfonso-core --lib -- \
//!  --ignored recording_replay`
//!
//! First every case as recorded: none says the service supports the
//! level, so none offers a change of it, and the level's members change
//! nothing else a read gives. Then, apart, a control that adds only the
//! support flag to the reads with a level, and to the fresh read the first
//! write was made over: each reads as its level, and the request this app
//! makes for each recorded write is the recorded request.

use std::collections::BTreeMap;

use serde_json::Value;

use super::*;

/// The cases of the copy `AGENT_CONFIGURATION_RECORDING` names, by name.
fn recording() -> BTreeMap<String, Value> {
    let path = std::env::var_os("AGENT_CONFIGURATION_RECORDING")
        .expect("set AGENT_CONFIGURATION_RECORDING to a copy of the recording's samples.json");
    serde_json::from_slice(&std::fs::read(path).expect("the recording's copy")).unwrap()
}

/// A reply as the route delivers it: a body, or an error frame for a
/// reply that is a refusal (`code` with no `result`).
fn delivered(reply: &Value) -> Result<Vec<u8>, CallError> {
    if reply.get("result").is_none()
        && let Some(code) = reply.get("code").and_then(Value::as_str)
    {
        let mut error = ErrorBody::new(code, reply["message"].as_str().unwrap_or_default());
        error.detail = reply.get("detail").cloned();
        return Err(CallError::Module(error));
    }
    Ok(serde_json::to_vec(reply).unwrap())
}

fn bytes(reply: &Value) -> Vec<u8> {
    serde_json::to_vec(reply).unwrap()
}

/// `reply` without the two members the level is read from.
fn without_level(reply: &Value) -> Value {
    let mut plain = reply.clone();
    if let Some(result) = plain.get_mut("result").and_then(Value::as_object_mut) {
        result.remove("supportsAutonomyLevel");
        result.remove("autonomyLevel");
    }
    plain
}

/// The control: `reply` with only the support flag added.
fn supported(reply: &Value) -> Value {
    let mut control = reply.clone();
    control["result"]["supportsAutonomyLevel"] = json!(true);
    let mut back = control.clone();
    back["result"]
        .as_object_mut()
        .unwrap()
        .remove("supportsAutonomyLevel");
    assert_eq!(
        &back, reply,
        "the control adds the support flag and nothing else"
    );
    control
}

/// The level a read's `autonomyLevel` gives, as its own token.
fn recorded_level(level: &Value) -> Level {
    Level::from_json_number(&level.to_string())
        .unwrap_or_else(|| panic!("{level} is a level from 0 to 1"))
}

/// Each recorded write: the read it was made over (the support flag added
/// by the control), and what it answered.
const WRITES: [(&str, &str); 8] = [
    ("autonomy_set_zero", "fresh"),
    ("autonomy_set_04", "autonomy_zero"),
    ("autonomy_set_0372", "autonomy_04"),
    ("autonomy_set_09", "autonomy_0372"),
    ("autonomy_set_one", "autonomy_09"),
    ("autonomy_clear", "autonomy_one"),
    ("autonomy_replay", "fresh"),
    ("autonomy_stale", "autonomy_zero"),
];

/// The six reads of a Fonso's own level, with the level each holds.
const LEVEL_READS: [(&str, Option<&str>); 6] = [
    ("autonomy_zero", Some("0")),
    ("autonomy_04", Some("0.4")),
    ("autonomy_0372", Some("0.372")),
    ("autonomy_09", Some("0.9")),
    ("autonomy_one", Some("1")),
    ("autonomy_inherited", None),
];

/// A recording of Prefrontal's `agent.configuration` and `agent.configure`
/// requests and replies for a Fonso's autonomy level, made before the daemon
/// advertised `supportsAutonomyLevel`, kept as a `samples.json` outside this
/// repository. The test is skipped in ordinary runs; it runs only under
/// `--ignored` with `AGENT_CONFIGURATION_RECORDING` set to a copy of it.
#[test]
#[ignore = "skipped without AGENT_CONFIGURATION_RECORDING: replays Prefrontal's preliminary autonomy-level recording"]
fn recording_replay_every_case_unchanged_offers_no_change_of_the_level() {
    let cases = recording();
    assert_eq!(cases.len(), 73, "the recording's cases");
    let mut counted: BTreeMap<&str, usize> = BTreeMap::new();
    for (name, case) in &cases {
        let method = case["request"]["method"].as_str().unwrap();
        let params = &case["request"]["params"];
        let reply = &case["reply"];
        *counted.entry(method).or_default() += 1;
        match method {
            "agent.configuration" => match configuration_reply(delivered(reply)) {
                Ok(read) => {
                    assert_eq!(read.autonomy, Autonomy::Unavailable, "{name}");
                    assert_eq!(
                        configuration(&bytes(&without_level(reply))).as_ref(),
                        Ok(&read),
                        "{name}: the level's members change nothing else"
                    );
                    if params.get("personaId").is_some() {
                        assert_eq!(read.revision, None, "{name}: a preview has no revision");
                    }
                }
                Err(_) => assert!(reply.get("result").is_none(), "{name}: a refusal"),
            },
            "agent.configure" => {
                let answer = configure_reply(delivered(reply));
                match reply["result"]["revision"].as_u64() {
                    Some(revision) => {
                        assert_eq!(answer, Ok(Configured { revision }), "{name}")
                    }
                    None => assert!(answer.is_err(), "{name}: a refusal"),
                }
            }
            "agent.configuration_watch" => {
                for (frame, kind) in [
                    ("initial", HintKind::Resync),
                    ("changed", HintKind::Changed),
                ] {
                    let hinted = hint(&bytes(&reply[frame])).unwrap();
                    assert_eq!(hinted.kind, kind, "{name} {frame}");
                    assert_eq!(hinted.agent, params["agentId"].as_str().unwrap());
                    assert_eq!(hinted.revision, reply[frame]["revision"].as_u64());
                }
            }
            "agent.hire" => {
                let changes = params["configuration"].as_array().unwrap();
                assert!(
                    changes.iter().all(|change| change["kind"] != "autonomy"),
                    "{name}: a hire carries no level"
                );
            }
            other => panic!("{name}: a case of {other}"),
        }
    }
    assert_eq!(
        counted,
        BTreeMap::from([
            ("agent.configuration", 34),
            ("agent.configuration_watch", 1),
            ("agent.configure", 35),
            ("agent.hire", 3),
        ])
    );
}

/// A recording of Prefrontal's `agent.configuration` and `agent.configure`
/// requests and replies for a Fonso's autonomy level, made before the daemon
/// advertised `supportsAutonomyLevel`, kept as a `samples.json` outside this
/// repository. The test is skipped in ordinary runs; it runs only under
/// `--ignored` with `AGENT_CONFIGURATION_RECORDING` set to a copy of it.
#[test]
#[ignore = "skipped without AGENT_CONFIGURATION_RECORDING: replays Prefrontal's preliminary autonomy-level recording"]
fn recording_replay_with_only_the_support_flag_reads_each_level_and_rebuilds_each_write() {
    let cases = recording();
    let reply = |name: &str| &cases[name]["reply"];
    for (name, level) in LEVEL_READS.iter().copied().chain([("fresh", None)]) {
        let read = configuration(&bytes(&supported(reply(name)))).unwrap();
        let expected = match level {
            Some(text) => Autonomy::Override(Level::parse_text(text).unwrap()),
            None => Autonomy::Inherited,
        };
        assert_eq!(read.autonomy, expected, "{name}");
        if let Some(level) = reply(name)["result"].get("autonomyLevel") {
            assert_eq!(read.autonomy, Autonomy::Override(recorded_level(level)));
        }
        let plain = configuration(&bytes(reply(name))).unwrap();
        assert_eq!(
            Configuration {
                autonomy: Autonomy::Unavailable,
                ..read
            },
            plain,
            "{name}: the flag changes nothing else"
        );
    }
    for (name, over) in WRITES {
        let params = &cases[name]["request"]["params"];
        assert_eq!(cases[name]["request"]["method"], "agent.configure");
        let read = configuration(&bytes(&supported(reply(over)))).unwrap();
        let revision = read.revision.expect("a Fonso's read has a revision");
        assert_eq!(
            params["expectedRevision"],
            json!(revision),
            "{name} over {over}"
        );
        let [change] = params["changes"].as_array().unwrap().as_slice() else {
            panic!("{name}: one change");
        };
        let change = match &change["level"] {
            Value::Null => Change::Inherit,
            level => {
                assert!(level.is_f64(), "{name}: the level is sent as a number");
                Change::Set(recorded_level(level))
            }
        };
        let request = configure_autonomy(
            params["agentId"].as_str().unwrap(),
            change,
            revision,
            params["requestKey"].as_str().unwrap(),
        );
        assert_eq!(request.op().name(), "agent.configure");
        assert_eq!(request.params(), params, "{name}: the request as recorded");
        let answer = configure_reply(delivered(reply(name)));
        if name == "autonomy_stale" {
            assert_eq!(answer, Err(Refused::Changed(Some(6))));
        } else {
            let revision = reply(name)["result"]["revision"].as_u64().unwrap();
            assert_eq!(answer, Ok(Configured { revision }), "{name}");
        }
    }
    // The repeated key: the same request again, answered with the revision
    // its first answer gave.
    assert_eq!(
        cases["autonomy_replay"]["request"],
        cases["autonomy_set_zero"]["request"]
    );
    assert_eq!(reply("autonomy_replay"), reply("autonomy_set_zero"));
}
