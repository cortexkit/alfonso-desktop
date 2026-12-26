//! The Prefrontal writes that set or clear the person's hold on one Alfonso.

use serde::Deserialize;
use serde_json::{Value, json};
use subc_client_rs::{CallError, CallOptions};

use super::{Op, decode, log_write_refusal};
use crate::{dnd::HoldKind, gate::Operation, model::HoldClaim};

/// One write to the person's hold on an Alfonso. `Set` is Do not disturb and
/// `Sleep` the all-delivery hold; each carries its deadline in Unix
/// milliseconds, or `None` for a hold that lasts until the person ends it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Set(Option<i64>),
    Clear,
    Sleep(Option<i64>),
    Wake,
}

impl Change {
    pub fn hold(self) -> HoldKind {
        match self {
            Self::Set(_) | Self::Clear => HoldKind::DoNotDisturb,
            Self::Sleep(_) | Self::Wake => HoldKind::Sleep,
        }
    }

    pub fn op(self) -> Op {
        match self {
            Self::Set(_) | Self::Sleep(_) => Op::CoreDndSet,
            Self::Clear | Self::Wake => Op::CoreDndClear,
        }
    }

    pub fn params(self, agent: &str) -> Value {
        let kind = match self.hold() {
            HoldKind::DoNotDisturb => "agent",
            HoldKind::Sleep => "agent_move",
        };
        self.scoped_params(json!({"agent_id": agent, "kind": kind}))
    }

    /// A hold with no deadline leaves `until_ms` out of the request. Prefrontal
    /// reads that as "until cleared"; a null in its place is not the same.
    fn scoped_params(self, scope: Value) -> Value {
        match self {
            Self::Set(Some(until_ms)) | Self::Sleep(Some(until_ms)) => {
                json!({"scope": scope, "until_ms": until_ms})
            }
            Self::Set(None) | Self::Clear | Self::Sleep(None) | Self::Wake => {
                json!({"scope": scope})
            }
        }
    }

    /// A press authorizes the same agent and deadline that the request names.
    /// A hold with no deadline is named by its scope kind alone, which no
    /// deadline's digits can equal, so a press for one never authorizes the
    /// other.
    pub fn operation(self, agent: &str) -> Operation {
        Operation {
            kind: self.op().name(),
            target: agent.to_owned(),
            choice: match self {
                Self::Set(Some(until_ms)) => until_ms.to_string(),
                Self::Set(None) => "agent".into(),
                Self::Clear => String::new(),
                Self::Sleep(Some(until_ms)) => format!("agent_move:{until_ms}"),
                Self::Sleep(None) | Self::Wake => "agent_move".into(),
            },
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Done {
    Set { replaced_until_ms: Option<i64> },
    Cleared { cleared: bool },
    SleepChanged { held: bool, held_by: Vec<HoldClaim> },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    UntilNotInFuture,
    UnknownHead,
    InvalidRequest,
    OperatorRequired,
    Moving,
    Moved,
    Unanswered,
}

impl Failure {
    fn from_code(code: &str) -> Self {
        match code {
            "until_not_in_future" => Self::UntilNotInFuture,
            "unknown_head" => Self::UnknownHead,
            "invalid_request" => Self::InvalidRequest,
            // A Sleep or Do not disturb with no end from a caller Prefrontal
            // doesn't take as the person: for this app, the computer didn't
            // accept it. The app never retries it with a deadline instead.
            "operator_required" | "person_route_required" => Self::OperatorRequired,
            "agent_move_frozen" | "agent_moving" => Self::Moving,
            "agent_move_released" | "agent_held_elsewhere" => Self::Moved,
            _ => Self::Unanswered,
        }
    }
}

#[derive(Deserialize)]
struct SetReply {
    ok: bool,
    replaced_until_ms: Option<i64>,
}

#[derive(Deserialize)]
struct ClearReply {
    ok: bool,
    cleared: bool,
}

#[derive(Deserialize)]
struct SleepReply {
    ok: bool,
    held: bool,
    held_by: Vec<HoldClaim>,
}

/// Prefrontal wraps successful replies in `result` but sends refusals as error frames.
pub fn outcome(change: Change, answer: Result<Vec<u8>, CallError>) -> Result<Done, Failure> {
    let body = match answer {
        Ok(body) => body,
        Err(CallError::Module(refusal)) => {
            log_write_refusal("prefrontal", change.op().name(), &refusal);
            return Err(Failure::from_code(&refusal.code));
        }
        Err(error) => {
            crate::log_line!("prefrontal {}: {error}", change.op().name());
            return Err(Failure::Unanswered);
        }
    };
    let done = match change {
        Change::Set(_) => decode::<SetReply>(&body)
            .ok()
            .filter(|r| r.ok)
            .map(|r| Done::Set {
                replaced_until_ms: r.replaced_until_ms,
            }),
        Change::Clear => decode::<ClearReply>(&body)
            .ok()
            .filter(|r| r.ok)
            .map(|r| Done::Cleared { cleared: r.cleared }),
        Change::Sleep(_) | Change::Wake => decode::<SleepReply>(&body)
            .ok()
            .filter(|r| r.ok)
            .map(|r| Done::SleepChanged {
                held: r.held,
                held_by: r.held_by,
            })
            .or_else(|| {
                // Clearing a claim that is not held may report only
                // that nothing was cleared.
                (change == Change::Wake
                    && decode::<ClearReply>(&body).is_ok_and(|r| r.ok && !r.cleared))
                .then_some(Done::Cleared { cleared: false })
            }),
    };
    done.ok_or_else(|| {
        crate::log_line!("prefrontal {}: unreadable reply", change.op().name());
        Failure::Unanswered
    })
}

pub async fn send(
    write: &super::conn::Write,
    agent: &str,
    change: Change,
    options: CallOptions,
) -> Result<Done, Failure> {
    outcome(
        change,
        write
            .call_move_only(change.op(), &change.params(agent), options)
            .await,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wire::request;

    #[test]
    fn wake_that_cleared_nothing_is_done_and_move_refusals_are_not_successes() {
        let reply = br#"{"result":{"ok":true,"cleared":false}}"#.to_vec();
        assert_eq!(
            outcome(Change::Wake, Ok(reply)),
            Ok(Done::Cleared { cleared: false })
        );
        for (code, expected) in [
            ("agent_move_frozen", Failure::Moving),
            ("agent_move_released", Failure::Moved),
        ] {
            let refusal =
                serde_json::from_value(json!({"code": code, "message": "Refused"})).unwrap();
            assert_eq!(
                outcome(Change::Wake, Err(CallError::Module(refusal))),
                Err(expected)
            );
        }
    }
    use crate::wire::residence::Residence;

    fn check_request(sample: &str, change: Change) -> Value {
        let value: Value = serde_json::from_str(sample).unwrap();
        let scope = &value["request"]["params"]["scope"];
        let params = match scope["kind"].as_str().unwrap() {
            "agent" | "agent_move" => change.params(scope["agent_id"].as_str().unwrap()),
            _ => change.scoped_params(scope.clone()),
        };
        let (route, _, body) = request(change.op(), &params);
        assert_eq!(
            route,
            super::super::RouteTarget::ManagementSurface {
                module_id: super::super::PREFRONTAL.into(),
            }
        );
        let raw = sample.split_once(r#""request":"#).unwrap().1;
        let mut stream = serde_json::Deserializer::from_str(raw).into_iter::<Value>();
        stream.next().unwrap().unwrap();
        assert_eq!(body, raw.as_bytes()[..stream.byte_offset()]);
        value
    }

    #[test]
    fn dnd_requests_and_successes_match_the_pin() {
        for (sample, change, done) in [
            (
                fixture!("agent-dnd-v1/set-agent.json"),
                Change::Set(Some(1_700_000_120_000)),
                Done::Set {
                    replaced_until_ms: None,
                },
            ),
            (
                fixture!("agent-dnd-v1/set-fleet.json"),
                Change::Set(Some(1_700_000_060_000)),
                Done::Set {
                    replaced_until_ms: None,
                },
            ),
            (
                fixture!("agent-dnd-v1/clear-agent.json"),
                Change::Clear,
                Done::Cleared { cleared: true },
            ),
            // Holds with no deadline: the request bytes must match the
            // recorded fixture, which leaves `until_ms` out rather than
            // sending it as null.
            (
                fixture!("agent-dnd-v1/set-agent-indefinite.json"),
                Change::Set(None),
                Done::Set {
                    replaced_until_ms: None,
                },
            ),
            (
                fixture!("agent-dnd-v1/set-fleet-indefinite.json"),
                Change::Set(None),
                Done::Set {
                    replaced_until_ms: Some(1_700_000_060_000),
                },
            ),
            (
                fixture!("agent-dnd-v1/clear-fleet-indefinite.json"),
                Change::Clear,
                Done::Cleared { cleared: true },
            ),
        ] {
            let pinned = check_request(sample, change);
            let body = serde_json::to_vec(&json!({ "result": pinned["result"] })).unwrap();
            assert_eq!(outcome(change, Ok(body)), Ok(done));
        }
    }

    #[test]
    fn dnd_with_no_deadline_omits_until_ms_and_is_authorized_on_its_own() {
        for kind in ["agent", "agent_move"] {
            let change = match kind {
                "agent" => Change::Set(None),
                _ => Change::Sleep(None),
            };
            let (_, _, body) = request(change.op(), &change.params("desk"));
            assert_eq!(
                String::from_utf8(body).unwrap(),
                format!(
                    r#"{{"method":"dnd.set","params":{{"scope":{{"agent_id":"desk","kind":"{kind}"}}}}}}"#
                ),
                "a hold with no deadline sent until_ms"
            );
        }
        assert_eq!(
            Change::Set(None).operation("desk"),
            Operation {
                kind: "dnd.set",
                target: "desk".into(),
                choice: "agent".into(),
            }
        );
        // Each write, timed or not, and each Alfonso, is its own authorization.
        let deadline = 1_700_000_120_000;
        let operations = [
            Change::Set(Some(deadline)),
            Change::Set(None),
            Change::Clear,
            Change::Sleep(Some(deadline)),
            Change::Sleep(None),
            Change::Wake,
        ]
        .map(|change| change.operation("desk"));
        for (at, operation) in operations.iter().enumerate() {
            for other in &operations[at + 1..] {
                assert_ne!(operation, other);
            }
        }
        assert_ne!(
            Change::Set(None).operation("desk"),
            Change::Set(None).operation("other")
        );
    }

    #[test]
    fn dnd_fleet_rows_keep_layers_with_no_deadline() {
        let pinned: Value =
            serde_json::from_str(fixture!("agent-dnd-v1/fleet-user-layers-indefinite.json"))
                .unwrap();
        let row: Residence = serde_json::from_value(pinned["result"]["agents"][0].clone()).unwrap();
        assert_eq!(
            row.dnd_layers
                .iter()
                .map(|hold| (hold.layer.as_str(), hold.until_ms, hold.held_by.len()))
                .collect::<Vec<_>>(),
            [("user_fleet", None, 0), ("user_agent", None, 0)]
        );
    }

    #[test]
    fn dnd_sleep_requests_and_replies_match_the_pin() {
        let person = HoldClaim {
            claim: "person".into(),
            until_ms: None,
        };
        let restart = HoldClaim {
            claim: "restart".into(),
            until_ms: Some(1_700_000_060_000),
        };
        for (sample, change, held, held_by) in [
            (
                fixture!("agent-dnd-v1/person-hold.json"),
                Change::Sleep(None),
                true,
                vec![person.clone()],
            ),
            (
                fixture!("agent-dnd-v1/restart-hold.json"),
                Change::Sleep(restart.until_ms),
                true,
                vec![person.clone(), restart.clone()],
            ),
            (
                fixture!("agent-dnd-v1/restart-clear.json"),
                Change::Wake,
                true,
                vec![person.clone()],
            ),
            (
                fixture!("agent-dnd-v1/person-clear.json"),
                Change::Wake,
                false,
                vec![],
            ),
        ] {
            let pinned = check_request(sample, change);
            let body = serde_json::to_vec(&json!({"result": pinned["result"]})).unwrap();
            assert_eq!(
                outcome(change, Ok(body)),
                Ok(Done::SleepChanged { held, held_by })
            );
        }
        // The terminal's clear sample leaves a person claim. When the app
        // clears its own claim, the same success can leave a restart claim.
        let body = serde_json::to_vec(&json!({"result": {
            "ok": true, "cleared": true, "held": true,
            "held_by": [{"claim":"restart", "until_ms":restart.until_ms}]
        }}))
        .unwrap();
        assert_eq!(
            outcome(Change::Wake, Ok(body)),
            Ok(Done::SleepChanged {
                held: true,
                held_by: vec![restart]
            })
        );
        assert_ne!(
            Change::Clear.operation("desk"),
            Change::Wake.operation("desk")
        );
        assert_ne!(
            Change::Set(Some(1)).operation("desk"),
            Change::Sleep(Some(1)).operation("desk")
        );
    }

    #[test]
    fn dnd_sleep_fleet_rows_match_the_pin() {
        let person = HoldClaim {
            claim: "person".into(),
            until_ms: None,
        };
        for (sample, claims) in [
            (
                fixture!("agent-dnd-v1/fleet-person-hold.json"),
                vec![person.clone()],
            ),
            (
                fixture!("agent-dnd-v1/fleet-restart-hold.json"),
                vec![
                    person.clone(),
                    HoldClaim {
                        claim: "restart".into(),
                        until_ms: Some(1_700_000_060_000),
                    },
                ],
            ),
            (
                fixture!("agent-dnd-v1/fleet-restart-clear.json"),
                vec![person],
            ),
            (fixture!("agent-dnd-v1/fleet-person-clear.json"), vec![]),
        ] {
            let pinned: Value = serde_json::from_str(sample).unwrap();
            let row: Residence =
                serde_json::from_value(pinned["result"]["agents"][0].clone()).unwrap();
            if claims.is_empty() {
                assert!(row.dnd_layers.is_empty());
            } else {
                assert_eq!(row.dnd_layers.len(), 1);
                let layer = &row.dnd_layers[0];
                assert_eq!(layer.layer, "move_hold");
                assert_eq!(layer.until_ms, None);
                assert_eq!(layer.held_by, claims);
            }
        }
    }

    #[test]
    fn dnd_refusal_frames_match_the_pin() {
        use Failure::*;
        let future = Change::Set(Some(1_700_000_060_000));
        for (sample, change, failure, code) in [
            (
                fixture!("agent-dnd-v1/refused-until-not-in-future.json"),
                Change::Set(Some(1_700_000_000_000)),
                UntilNotInFuture,
                "until_not_in_future",
            ),
            (
                fixture!("agent-dnd-v1/refused-unknown-head.json"),
                future,
                UnknownHead,
                "unknown_head",
            ),
            (
                fixture!("agent-dnd-v1/refused-blank-agent.json"),
                future,
                InvalidRequest,
                "invalid_request",
            ),
            (
                fixture!("agent-dnd-v1/refused-unknown-scope-kind.json"),
                future,
                InvalidRequest,
                "invalid_request",
            ),
            (
                fixture!("agent-dnd-v1/refused-not-operator.json"),
                Change::Clear,
                OperatorRequired,
                "operator_required",
            ),
            // A hold with no deadline from a route Prefrontal doesn't take as
            // the person: Do not disturb on the fleet scope, Sleep on one
            // Alfonso's. Both are refused outright, never taken as lost.
            (
                fixture!("agent-dnd-v1/refused-user-dnd-person-route-required.json"),
                Change::Set(None),
                OperatorRequired,
                "person_route_required",
            ),
            (
                fixture!("agent-dnd-v1/refused-person-route-required.json"),
                Change::Sleep(None),
                OperatorRequired,
                "person_route_required",
            ),
        ] {
            let pinned = check_request(sample, change);
            assert_eq!(pinned["frame"], "error");
            let refusal: subc_protocol::ErrorBody =
                serde_json::from_value(pinned["reply"].clone()).unwrap();
            assert_eq!(refusal.code, code);
            assert_eq!(
                outcome(change, Err(CallError::Module(refusal))),
                Err(failure)
            );
        }
    }

    #[test]
    fn dnd_decodes_a_replacement_but_not_a_bare_or_negative_answer() {
        let set = Change::Set(Some(1_700_000_120_000));
        let reply = |body: &str| outcome(set, Ok(body.as_bytes().to_vec()));
        assert_eq!(
            reply(r#"{"result":{"ok":true,"replaced_until_ms":1700000060000}}"#),
            Ok(Done::Set {
                replaced_until_ms: Some(1_700_000_060_000)
            })
        );
        for body in [
            r#"{"ok":true,"replaced_until_ms":null}"#,
            r#"{"result":{"ok":false}}"#,
            "",
        ] {
            assert_eq!(reply(body), Err(Failure::Unanswered));
        }
    }

    #[test]
    fn dnd_residence_observations_read_all_layers_and_their_removal() {
        for (sample, row, layers) in [
            (
                fixture!("agent-dnd-v1/fleet-three-layers-active.json"),
                "/agents/0",
                &["user_fleet", "user_agent", "agent_self"][..],
            ),
            (
                fixture!("agent-dnd-v1/watch-partial-expiry.json"),
                "/changed/0/row",
                &["user_agent", "agent_self"],
            ),
            (
                fixture!("agent-dnd-v1/watch-agent-self-remains.json"),
                "/changed/0/row",
                &["agent_self"],
            ),
            (
                fixture!("agent-dnd-v1/watch-full-expiry.json"),
                "/changed/0/row",
                &[],
            ),
        ] {
            let value: Value = serde_json::from_str(sample).unwrap();
            let row: Residence =
                serde_json::from_value(value.pointer(row).unwrap().clone()).unwrap();
            let expected = layers
                .iter()
                .map(|layer| {
                    (
                        *layer,
                        match *layer {
                            "user_fleet" => 1_700_000_060_000,
                            "user_agent" => 1_700_000_120_000,
                            "agent_self" => 1_700_000_180_000,
                            _ => unreachable!(),
                        },
                    )
                })
                .collect::<Vec<_>>();
            assert_eq!(
                row.dnd_layers
                    .iter()
                    .map(|h| (h.layer.as_str(), h.until_ms.expect("these holds end")))
                    .collect::<Vec<_>>(),
                expected
            );
        }
    }
}
