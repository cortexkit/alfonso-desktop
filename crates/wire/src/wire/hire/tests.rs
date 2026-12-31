//! Every case of Prefrontal's `hire-app-v1` samples that this app sends or
//! reads: each buildable request is rebuilt by the builder the app uses and
//! compared with the sample, and each reply is read as the app reads it.

use serde_json::{Value, json};

use super::*;
use crate::wire::{
    asks, details,
    reporting::ReportLink,
    residence::{Residence, Workspace},
};

mod proposal_tests;

const SAMPLES: &str = include_str!("../../../../../fixtures/hire-app-v1/samples.json");

fn samples() -> serde_json::Map<String, Value> {
    serde_json::from_str(SAMPLES).expect("the pinned samples")
}

fn case(name: &str) -> Value {
    samples()
        .remove(name)
        .unwrap_or_else(|| panic!("no sample {name}"))
}

/// The reply's bytes as the module sends them: the samples keep the
/// `{"result": …}` wrapping of Prefrontal's management surface.
fn served(case: &Value) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&case["reply"]).unwrap())
}

/// The hire a sample's request asks for, as the form or a proposal would
/// fill it in.
fn asked(params: &Value) -> (Hire, String) {
    let text = |key: &str| params[key].as_str().unwrap().to_owned();
    let hire = Hire {
        name: text("name"),
        tag: text("tag"),
        persona: match params["persona"]["package"].as_str() {
            Some(package) => HirePersona::Catalog {
                package: package.to_owned(),
            },
            None => HirePersona::ById(text("persona")),
        },
        configuration: Vec::new(),
        purpose: params["purpose"].as_str().map(str::to_owned),
        harness: text("harness"),
        model: serde_json::from_value(params["model"].clone()).unwrap(),
        placement: Placement::read(&params["placement"]).expect("a buildable hire placement"),
        proposal: params["proposal"].as_str().map(str::to_owned),
        avatar: params.get("avatar").map(|avatar| NewAvatar {
            kind: avatar["type"].as_str().unwrap().to_owned(),
            genome: hex::decode(avatar["genome"].as_str().expect("a genome"))
                .unwrap()
                .into(),
            version: avatar["version"]
                .as_u64()
                .map(|value| value.try_into().unwrap()),
        }),
        start_folder: params["start_folder"].as_str().map(str::to_owned),
    };
    (hire, text("request_key"))
}

#[test]
fn the_hire_request_names_only_the_model_options_chosen() {
    let mut expected = case("hire-supervised-resumed")["request"].clone();
    let (mut draft, key) = asked(&expected["params"]);
    for (effort, speed, model) in [
        (
            None,
            None,
            json!({"provider": "anthropic", "model": "claude-opus-4-7"}),
        ),
        (
            Some("high"),
            None,
            json!({"provider": "anthropic", "model": "claude-opus-4-7", "variant": "high"}),
        ),
        (
            None,
            Some("fast"),
            json!({"provider": "anthropic", "model": "claude-opus-4-7", "service_tier": "fast"}),
        ),
        (
            Some("high"),
            Some("fast"),
            json!({"provider": "anthropic", "model": "claude-opus-4-7", "variant": "high", "service_tier": "fast"}),
        ),
    ] {
        draft.model.variant = effort.map(str::to_owned);
        draft.model.service_tier = speed.map(str::to_owned);
        expected["params"]["model"] = model;
        let request = hire(&draft, &key);
        let sent: Value = serde_json::from_slice(&request.body()).unwrap();
        assert_eq!(sent, expected);
        let authorized: Value = serde_json::from_str(&request.operation().choice).unwrap();
        assert_eq!(authorized, expected);
    }
}

#[test]
fn a_hire_proposal_keeps_the_options_in_its_frozen_model() {
    let list = case("ask-list-open-proposals")["reply"].clone();
    let (rows, _) = asks::pending(&serde_json::to_vec(&list).unwrap()).unwrap();
    let mut frozen = rows[0].hire_decision.as_deref().unwrap().clone();
    frozen["model"]["variant"] = json!("high");
    frozen["model"]["service_tier"] = json!("fast");
    let Some(Decision::Hire(proposed)) = decision(&frozen) else {
        panic!("expected a hire proposal");
    };
    assert_eq!(json!(proposed.model.unwrap()), frozen["model"]);
}

#[test]
fn buildable_hire_samples_match_the_builder_and_all_replies_read() {
    let mut checked = 0;
    for (name, case) in samples() {
        if case["request"]["method"] != "agent.hire" {
            continue;
        }
        let params = &case["request"]["params"];
        let placement = &params["placement"];
        // The app sends neither two destinations nor a reporting line for a
        // workspace head. It always sends a complete byte string for an
        // avatar. Check the replies even when it can't build the request.
        if name == "hire-invalid-params" || placement.get("reports_to").is_some() {
            assert_eq!(Placement::read(placement), None, "{name}");
        } else if name == "hire-avatar-wrong-length" {
            let genome = params["avatar"]["genome"].as_str().unwrap();
            assert_eq!(hex::decode(genome), Err(hex::FromHexError::OddLength));
        } else if name == "hire-avatar-wild" {
            assert!(params["avatar"].get("genome").is_none());
        } else {
            let (hire, key) = asked(params);
            let request = super::hire(&hire, &key);
            assert_eq!(request.op(), Op::CoreAgentHire);
            assert_eq!(request.op().module(), Op::CoreAgentSetPersona.module());
            let body: Value = serde_json::from_slice(&request.body()).unwrap();
            assert_eq!(body, case["request"], "{name}");
        }
        let reply = &case["reply"]["result"];
        let read = hire_reply(served(&case)).unwrap_or_else(|_| panic!("{name} reads"));
        let code = reply["code"].as_str().map(str::to_owned);
        let agent = reply["agent_id"].as_str().map(str::to_owned);
        match reply["state"].as_str().unwrap() {
            "started" => assert_eq!(
                read,
                Hired::Started {
                    agent: agent.unwrap()
                },
                "{name}"
            ),
            "failed" => {
                let Hired::Failed {
                    step,
                    code: read_code,
                    agent: read_agent,
                    ..
                } = read
                else {
                    panic!("{name} read as {read:?}");
                };
                assert_eq!(Some(read_code), code, "{name}");
                assert_eq!(read_agent, agent, "{name}");
                assert!(!matches!(step, Step::Other(_)), "{name}: {step:?}");
            }
            "refused" => assert_eq!(
                read,
                Hired::Refused {
                    code: code.unwrap(),
                    detail: reply["detail"].as_str().map(str::to_owned),
                },
                "{name}"
            ),
            "abandoned" => assert_eq!(read, Hired::Abandoned { code, agent }, "{name}"),
            other => panic!("{name}: a state the samples don't hold: {other}"),
        }
        checked += 1;
    }
    assert_eq!(checked, 62);
}

#[test]
fn a_wrapped_hire_refusal_distinguishes_a_missing_prompt_from_timeout() {
    let reply = |detail| {
        hire_reply(Ok(json!({"result": {
            "state": "refused", "code": "operator_presence_unavailable", "detail": detail
        }})
        .to_string()
        .into_bytes()))
    };
    assert_eq!(
        reply(json!({"reason": "setup_required"})),
        Err(Failure::CannotAsk)
    );
    for detail in [json!({"reason": "timeout"}), json!("timeout")] {
        assert!(matches!(reply(detail), Ok(Hired::Refused { .. })));
    }
}

#[test]
fn the_paired_desktop_can_change_a_proposal_but_a_computer_cannot_answer_for_it() {
    let accepted = case("hire-change-first-paired-desktop");
    let refused = case("hire-change-first-paired-computer-refused");
    assert_eq!(accepted["request"], refused["request"]);
    assert_eq!(
        hire_reply(served(&accepted)),
        Ok(Hired::Started {
            agent: "agent_00000021".into()
        })
    );
    assert!(
        matches!(hire_reply(served(&refused)), Ok(Hired::Refused { code, .. }) if code == "caller_not_admitted")
    );
    for name in [
        "hire-nonlocal-start-folder",
        "hire-project-without-local-folders",
    ] {
        assert!(
            matches!(hire_reply(served(&case(name))), Ok(Hired::Refused { code, detail: Some(detail) }) if code == "folder_not_on_this_computer" && !detail.is_empty()),
            "{name}"
        );
    }
}

/// A hire that names its avatar sends it as Prefrontal's samples have it:
/// the type, generator version when supplied, and genome in hex (2,048
/// characters for a classic creature). A hire with none sends no `avatar`
/// member; an odd number of hex digits is refused with `invalid_params`.
#[test]
fn a_hire_sends_its_avatar_as_the_samples_have_it() {
    for name in ["hire-avatar-classic", "hire-avatar-sprouts"] {
        let case = case(name);
        let (hire, key) = asked(&case["request"]["params"]);
        let avatar = hire.avatar.clone().expect("an avatar");
        assert!(avatar.importable(), "{name}");
        let body: Value = serde_json::from_slice(&super::hire(&hire, &key).body()).unwrap();
        assert_eq!(
            body["params"]["avatar"].get("version"),
            case["request"]["params"]["avatar"].get("version"),
            "{name}: avatar.version must match the sample"
        );
        assert_eq!(body, case["request"], "{name}");
    }
    let classic = case("hire-avatar-classic");
    assert_eq!(
        classic["request"]["params"]["avatar"]["genome"]
            .as_str()
            .map(str::len),
        Some(2_048)
    );
    let (mut none, key) = asked(&classic["request"]["params"]);
    let mut paper = none.clone();
    let avatar = paper.avatar.as_mut().unwrap();
    avatar.kind = "creature.folded-paper".into();
    avatar.genome = vec![42; 16_384].into();
    avatar.version = Some(1);
    assert!(avatar.importable());
    assert_eq!(
        super::hire(&paper, &key).params()["avatar"],
        serde_json::json!({
            "type": "creature.folded-paper", "version": 1, "genome": "2a".repeat(16_384)
        })
    );
    let mut short = none.clone();
    let avatar = short.avatar.as_mut().unwrap();
    avatar.genome = vec![0].into();
    assert!(!avatar.importable());
    assert_eq!(super::hire(&short, &key).params()["avatar"]["genome"], "00");
    none.avatar = None;
    assert!(super::hire(&none, &key).params().get("avatar").is_none());
    assert_eq!(
        hire_reply(served(&case("hire-avatar-wrong-length"))),
        Ok(Hired::Refused {
            code: "invalid_params".into(),
            detail: None
        })
    );
}

#[test]
fn a_hire_places_itself_as_each_placement_is_sent() {
    for (name, placement) in [
        (
            "hire-project-head",
            Placement::Head {
                project: "project-reef".into(),
            },
        ),
        (
            "hire-supervised-resumed",
            Placement::Hire {
                project: "project-reef".into(),
            },
        ),
        (
            "hire-workspace-head",
            Placement::Cto {
                workspace: "workspace-ocean".into(),
                reports_to: None,
            },
        ),
    ] {
        let params = &case(name)["request"]["params"];
        assert_eq!(
            Placement::read(&params["placement"]),
            Some(placement.clone())
        );
        assert_eq!(placement.wire(), params["placement"], "{name}");
    }
    assert_eq!(
        Placement::read(&json!({"project_id": "p", "workspace_id": "w"})),
        None
    );
    assert_eq!(
        Placement::read(&json!({"role": "cto", "workspace_id": "workspace-ocean"})),
        None
    );
}

#[test]
fn a_workspace_hire_sends_the_sampled_workspace_head_request() {
    let hire = Hire {
        name: "workspace-head".into(),
        tag: "workspace-head".into(),
        persona: HirePersona::ById("@cortexkit/persona-swe-head".into()),
        configuration: Vec::new(),
        purpose: None,
        harness: "opencode2".into(),
        model: Selection::plain("anthropic", "claude-opus-4-7"),
        placement: Placement::Cto {
            workspace: "workspace-ocean".into(),
            reports_to: None,
        },
        proposal: None,
        avatar: None,
        start_folder: None,
    };
    let request = super::hire(&hire, "workspace-head");
    let sent: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(
        sent,
        case("hire-workspace-head")["request"],
        "workspace hire must send the sampled workspace_head placement"
    );
}

/// A workspace head hired under another sends `reports_to` in its placement,
/// as Prefrontal's sample of that hire does.
#[test]
fn a_workspace_head_hired_under_another_sends_the_sampled_reports_to() {
    let placement = Placement::Cto {
        workspace: "workspace-ocean".into(),
        reports_to: Some("agent_00000003".into()),
    };
    let hire = Hire {
        name: "reports-to".into(),
        tag: "reports-to".into(),
        persona: HirePersona::ById("@cortexkit/persona-swe-head".into()),
        configuration: Vec::new(),
        purpose: Some("Triage new GitHub issues for this project.".into()),
        harness: "opencode2".into(),
        model: Selection::plain("anthropic", "claude-opus-4-7"),
        placement: placement.clone(),
        proposal: None,
        avatar: None,
        start_folder: None,
    };
    let sent: Value = serde_json::from_slice(&super::hire(&hire, "reports-to").body()).unwrap();
    assert_eq!(
        sent,
        case("hire-workspace-head-under-supervisor")["request"]
    );
    // A proposal's placement with `reports_to` still isn't copied into a
    // changed hire.
    assert_eq!(Placement::read(&placement.wire()), None);
}

#[test]
fn a_hire_that_failed_names_its_step_and_the_same_request_carries_on() {
    let failed = case("hire-first-note-failed");
    assert_eq!(
        hire_reply(served(&failed)),
        Ok(Hired::Failed {
            step: Step::Note,
            code: "note_failed".into(),
            agent: Some("agent_00000004".into()),
            detail: None,
        })
    );
    // The same answer with Prefrontal's own sentence for the cause.
    let mut detailed = failed.clone();
    let cause = "The word-guard module didn’t answer in time.";
    detailed["reply"]["result"]["detail"] = json!(cause);
    assert!(matches!(
        hire_reply(served(&detailed)),
        Ok(Hired::Failed { detail: Some(detail), .. }) if detail == cause
    ));
    // Try again sends what failed, byte for byte, under the same key, and
    // Prefrontal carries the same hire on to its start.
    let resumed = case("hire-supervised-resumed");
    assert_eq!(failed["request"], resumed["request"]);
    assert_eq!(resumed["request"], case("hire-exact-replay")["request"]);
    assert_eq!(
        hire_reply(served(&resumed)),
        Ok(Hired::Started {
            agent: "agent_00000004".into()
        })
    );
    let steps = [
        ("hire-identity-pending", Step::Identity),
        ("hire-persona-failed", Step::Persona),
        ("hire-start-failed", Step::Chat),
        ("hire-first-note-failed", Step::Note),
        ("hire-supervisor-notice-failed", Step::Supervisor),
    ];
    for (name, expected) in steps {
        let Ok(Hired::Failed { step, .. }) = hire_reply(served(&case(name))) else {
            panic!("{name} failed");
        };
        assert_eq!(step, expected, "{name}");
    }
    // Before its identity exists a failed hire names no Alfonso.
    let Ok(Hired::Failed { agent, .. }) = hire_reply(served(&case("hire-identity-pending"))) else {
        unreachable!()
    };
    assert_eq!(agent, None);
}

#[test]
fn a_hire_refused_inside_the_reply_logs_its_code_once_without_the_form() {
    let mut reply = case("hire-identity-refused")["reply"].clone();
    let body = &mut reply["result"];
    body["code"] = json!("unrecognized_hire_reason");
    body["detail"] = json!("A private field from the form\nsecond line");
    body["name"] = json!("Private name");
    body["message"] = json!("Free text from the request");
    let lines = crate::log::capture(|| {
        assert_eq!(
            hire_reply(Ok(serde_json::to_vec(&reply).unwrap())),
            Ok(Hired::Refused {
                code: "unrecognized_hire_reason".into(),
                detail: Some("A private field from the form\nsecond line".into()),
            })
        );
    });
    assert_eq!(lines.len(), 1, "the one refusal needs a diagnostic");
    let line = &lines[0];
    assert!(
        line.contains("agent.hire") && line.contains("unrecognized_hire_reason"),
        "{line}"
    );
    assert_eq!(line.lines().count(), 1);
    assert!(
        !line.contains("private field")
            && !line.contains("Private name")
            && !line.contains("Free text")
    );
}

#[test]
fn an_unreadable_hire_reply_is_no_answer_and_a_module_refusal_is_its_code() {
    assert_eq!(
        hire_reply(Ok(br#"{"result":{"state":"thinking"}}"#.to_vec())),
        Err(Failure::Unanswered)
    );
    let refusal = CallError::Module(
        serde_json::from_value(json!({"code": "invalid_request", "message": "no"})).unwrap(),
    );
    assert_eq!(
        hire_reply(Err(refusal)),
        Err(Failure::Refused("invalid_request".into()))
    );
}

#[test]
fn the_persona_choices_before_a_hire_name_no_alfonso_and_mark_none_current() {
    let sample = case("persona-choices-before-hire");
    let request = persona_choices();
    assert_eq!(request.op().name(), sample["request"]["method"]);
    assert_eq!(request.params(), &sample["request"]["params"]);
    let choices = crate::wire::agent_details::persona_choices_reply(served(&sample)).unwrap();
    let ids: Vec<_> = choices
        .choices
        .iter()
        .map(|choice| {
            (
                choice.persona.id.as_str(),
                choice.current,
                choice.selectable,
                choice.is_default,
            )
        })
        .collect();
    assert_eq!(
        ids,
        [("@cortexkit/persona-swe-head", false, true, Some(true))]
    );
}

#[test]
fn a_purpose_is_set_as_typed_and_cleared_with_null() {
    let set = case("set-purpose");
    let params = &set["request"]["params"];
    let request = set_purpose(
        params["agent_id"].as_str().unwrap(),
        params["purpose"].as_str(),
    );
    assert_eq!(request.op().name(), "agent.set_purpose");
    assert_eq!(request.params(), params);
    assert_eq!(
        set_purpose_reply(served(&set)),
        Ok(PurposeSet {
            agent: "agent_00000003".into(),
            purpose: Some("Triage new GitHub issues for this project.".into()),
        })
    );
    let clear = case("clear-purpose");
    let request = set_purpose("agent_00000003", None);
    assert_eq!(request.params(), &clear["request"]["params"]);
    assert_eq!(
        set_purpose_reply(served(&clear)),
        Ok(PurposeSet {
            agent: "agent_00000003".into(),
            purpose: None,
        })
    );
    assert_eq!(
        set_purpose_reply(Ok(
            br#"{"result":{"code":"purpose_required","state":"refused"}}"#.to_vec()
        )),
        Err(Failure::Refused("purpose_required".into()))
    );
}

#[test]
fn details_read_a_hires_purpose_and_whom_it_reports_to() {
    let read = |name: &str| {
        let reply = serde_json::to_vec(&case(name)["reply"]).unwrap();
        details::details(&reply).unwrap().0
    };
    let hired = read("details-supervised-alfonso");
    assert_eq!(
        hired.purpose.as_deref(),
        Some("Triage new GitHub issues for this project.")
    );
    assert_eq!(hired.supervisor.as_deref(), Some("agent_00000002"));
    assert_eq!(hired.reporting, Default::default());
    assert_eq!((hired.seat, hired.workspace), (None, None));
    let head = read("details-workspace-head");
    assert_eq!(
        head.purpose.as_deref(),
        Some("Triage new GitHub issues for this project.")
    );
    assert_eq!(head.supervisor, None);
    assert_eq!(head.reporting.reports_to, None);
    assert_eq!(
        head.reporting.reports,
        Some(vec![ReportLink {
            agent_id: "agent_00000011".into(),
            name: "reports-to".into()
        }])
    );
    assert_eq!(head.seat.as_deref(), Some("workspace_head"));
    assert_eq!(
        head.workspace,
        Some(Workspace {
            id: "workspace-ocean".into(),
            name: Some("Ocean Lab".into()),
        })
    );
    let cleared = read("details-purpose-cleared");
    assert_eq!((cleared.purpose, cleared.supervisor), (None, None));
}

#[test]
fn fleet_rows_name_a_hires_head_and_a_workspace_heads_seat() {
    let rows = &case("fleet-hired-agents")["reply"]["result"]["agents"];
    let rows: Vec<Residence> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| serde_json::from_value(row.clone()).unwrap())
        .collect();
    assert_eq!(rows.len(), 18);
    let row = |id: &str| rows.iter().find(|row| row.agent_id == id).unwrap();
    assert_eq!(
        (
            row("agent_00000002").supervisor_agent_id.as_deref(),
            row("agent_00000002").seat.as_deref(),
            row("agent_00000002").workspace.as_ref(),
        ),
        (None, None, None)
    );
    let head = row("agent_00000003");
    assert_eq!(head.seat.as_deref(), Some("workspace_head"));
    assert_eq!(
        head.workspace,
        Some(Workspace {
            id: "workspace-ocean".into(),
            name: Some("Ocean Lab".into()),
        })
    );
    assert_eq!(
        row("agent_00000004").supervisor_agent_id.as_deref(),
        Some("agent_00000002")
    );
    assert_eq!(head.reporting, Default::default());
    let child = row("agent_00000011");
    assert_eq!(
        child.reporting.reports_to,
        Some(ReportLink {
            agent_id: "agent_00000003".into(),
            name: "workspace-head".into()
        })
    );
    assert_eq!(child.reporting.reports, None, "fleet rows omit the list");
    // An absent ask count is unknown, not zero.
    assert_eq!(row("agent_0000000d").pending_ask_count, None);
}

fn proposed(name: &str, made: Option<&str>) -> Decision {
    Decision::Hire(Proposed {
        name: name.into(),
        tag: name.into(),
        placement: Some(Placement::Hire {
            project: "project-reef".into(),
        }),
        persona: Persona::Builtin("@cortexkit/persona-swe-head".into()),
        persona_digest: None,
        configuration: Vec::new(),
        picks: Vec::new(),
        purpose: Some("Triage new GitHub issues for this project.".into()),
        harness: "opencode2".into(),
        model: Some(Selection::plain("anthropic", "claude-opus-4-7")),
        made: made.map(str::to_owned),
        // Every sampled proposal freezes the project's one folder.
        start_folder: Some("/work/hire-app/project".into()),
    })
}

fn retire() -> Decision {
    Decision::Retire {
        agent: "agent_00000004".into(),
        name: "hiree".into(),
    }
}

#[test]
fn open_proposals_carry_their_decision_on_the_ask_and_an_ordinary_ask_none() {
    let list = serde_json::to_vec(&case("ask-list-open-proposals")["reply"]).unwrap();
    let (rows, unreadable) = asks::pending(&list).unwrap();
    assert!(unreadable.is_empty());
    let decisions: Vec<_> = rows
        .iter()
        .map(|row| (row.ask.id.as_str(), row.ask.hire.clone()))
        .collect();
    assert_eq!(
        decisions,
        [
            ("ask-hire-started", Some(proposed("proposed-alfonso", None))),
            ("ask-retire", Some(retire())),
        ]
    );
    // The reason is the head's own words; the context stays prose.
    assert_eq!(
        rows[0].ask.why.as_deref(),
        Some("New issues wait days for a first reply.")
    );
    // The watch's changed row reads as the list's does.
    let watched = &case("ask-watch-hire-proposal")["reply"]["changed"][0]["row"];
    let body = serde_json::to_vec(&json!({"result": [watched]})).unwrap();
    let (rows, _) = asks::pending(&body).unwrap();
    assert_eq!(rows[0].ask.hire, Some(proposed("proposed-alfonso", None)));
    // An ordinary ask, read open as `ask.get` serves it, proposes nothing.
    let ordinary = &case("ask-ordinary-no-proposal")["reply"]["result"];
    let body = serde_json::to_vec(&json!({"result": [ordinary]})).unwrap();
    let (rows, _) = asks::pending(&body).unwrap();
    assert_eq!(rows[0].ask.hire, None);
}

#[test]
fn an_answered_proposal_says_what_was_decided_and_what_it_made() {
    for (name, mut decided) in [
        (
            "ask-answered-hire-started",
            proposed("proposed-alfonso", None),
        ),
        (
            "ask-answered-hire-partial",
            proposed("partial-alfonso", None),
        ),
        ("ask-answered-retire", retire()),
        (
            "ask-answered-retire-merged",
            Decision::Retire {
                agent: "agent_00000006".into(),
                name: "start-failed".into(),
            },
        ),
    ] {
        let sample = case(name);
        if let Decision::Hire(hire) = &mut decided {
            let id = sample["reply"]["result"]["hireDecision"]["resultAgentId"]
                .as_str()
                .expect("an answered hire records who it made");
            hire.made = Some(id.into());
        }
        let request = read_proposal(sample["request"]["params"]["requestID"].as_str().unwrap());
        assert_eq!(request.op().name(), sample["request"]["method"]);
        assert_eq!(request.params(), &sample["request"]["params"]);
        let body = serde_json::to_vec(&sample["reply"]).unwrap();
        let (ask, _) = asks::closed(&body).unwrap().unwrap();
        assert_eq!(ask.hire, Some(decided), "{name}");
        assert_eq!(ask.answer.as_deref(), Some("Approve"));
    }
}

#[test]
fn answering_a_proposal_names_exactly_its_option() {
    let approve = answer("ask-hire-started", Answer::Approve, None, 1_700_000_000_001);
    assert_eq!(approve.op(), Op::CoreAskAnswer);
    assert_eq!(
        approve.params(),
        &json!({"answer": "Approve", "answeredAt": 1_700_000_000_001_i64, "requestID": "ask-hire-started"})
    );
    let decline = answer("ask-retire", Answer::Decline, None, 5);
    assert_eq!(decline.params()["answer"], "Decline");
    assert_eq!(
        answer_reply(Ok(br#"{"result":{"ok":true}}"#.to_vec())),
        Ok(())
    );
}

/// Both sampled declines are the request the builder makes, the reply as
/// typed or no `reply` member at all, and Prefrontal's wrapped answer to
/// each reads as taken.
#[test]
fn a_decline_is_sent_with_its_reply_as_sampled_or_without_one() {
    for (name, reply) in [
        (
            "ask-decline-with-reply",
            Some("  Not yet: wait until the workspace head has settled in.  "),
        ),
        ("ask-decline-without-reply", None),
    ] {
        let sample = case(name);
        let params = &sample["request"]["params"];
        let request = answer(
            params["requestID"].as_str().unwrap(),
            Answer::Decline,
            reply,
            params["answeredAt"].as_i64().unwrap(),
        );
        assert_eq!(request.op().name(), sample["request"]["method"], "{name}");
        assert_eq!(request.params(), params, "{name}");
        assert_eq!(answer_reply(served(&sample)), Ok(()), "{name}");
    }
    // Prefrontal keeps the reply trimmed on the proposal it answers.
    let taken = &case("ask-decline-with-reply")["reply"]["result"]["request"];
    assert_eq!(
        taken["hireDecision"]["reply"],
        "Not yet: wait until the workspace head has settled in."
    );
}

/// Prefrontal's refusal of a reply comes bare, as a module error, and reads
/// in the app's words; the ask stays open for another press.
#[test]
fn a_refused_reply_reads_in_words_and_leaves_the_proposal_open() {
    let sample = case("ask-approve-with-reply-refused");
    assert_eq!(sample["reply"]["code"], "invalid_request");
    assert!(sample["reply"].get("result").is_none(), "a bare refusal");
    let error = CallError::Module(serde_json::from_value(sample["reply"].clone()).unwrap());
    let refused = answer_reply(Err(error)).unwrap_err();
    assert_eq!(
        refused.reason,
        "Your reply wasn\u{2019}t taken, so nothing was declined. A reply is plain text of up to \
         2,000 characters."
    );
    assert!(refused.answered && !refused.maybe_sent && !refused.closed);
    // Another invalid request keeps the general words.
    let other = CallError::Module(
        serde_json::from_value(json!({"code": "invalid_request", "message": "no"})).unwrap(),
    );
    assert_eq!(
        answer_reply(Err(other)).unwrap_err().reason,
        "This computer refused the answer."
    );
}

#[test]
fn a_changed_proposal_becomes_a_hire_that_names_it() {
    let Decision::Hire(offer) = proposed("proposed-alfonso", None) else {
        unreachable!()
    };
    assert!(offer.changeable());
    // The refused sample's request names its proposal.
    let refused = &case("hire-proposal-not-open")["request"]["params"];
    let (hire, key) = asked(refused);
    assert!(hire.proposal.is_some());
    assert_eq!(super::hire(&hire, &key).params(), refused);
    let unreadable = Proposed {
        placement: None,
        ..offer
    };
    assert!(!unreadable.changeable());
}
