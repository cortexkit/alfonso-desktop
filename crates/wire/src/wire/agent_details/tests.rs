use super::*;

const WRITES: &str = include_str!("../../../../../fixtures/projects-place-v1/alfonso-writes.json");

fn response(record: &Value) -> Result<Vec<u8>, CallError> {
    let reply = &record["reply"];
    if reply.get("result").is_some() {
        Ok(serde_json::to_vec(reply).unwrap())
    } else {
        Err(CallError::Module(
            serde_json::from_value(reply.clone()).unwrap(),
        ))
    }
}

/// How the refusal `code` reads. The recordings' check of the person names no
/// reason, which stands for a computer that couldn't ask.
fn refused(code: &str) -> Failure {
    match code {
        "operator_presence_unavailable" => Failure::CannotAsk,
        code => Failure::Refused(code.into()),
    }
}

#[test]
fn details_identity_writes_match_every_rename_and_dispose_record() {
    let mut checked = 0;
    for line in WRITES.lines().filter(|line| line.contains("\"request\":")) {
        let record: Value = serde_json::from_str(line.trim().trim_end_matches(',')).unwrap();
        let method = record["request"]["method"].as_str().unwrap();
        if method == "agent.set_avatar" {
            continue;
        }
        let (_, after) = line.split_once("\"request\":").unwrap();
        let (exact, _) = after.split_once(",\"principal\":").unwrap();
        let params = &record["request"]["params"];
        let agent = params["agent_id"].as_str().unwrap();
        let key = params["request_key"].as_str().unwrap();
        let case = record["case"].as_str().unwrap();
        let reply = &record["reply"]["result"];
        let refusal = record["reply"]["code"].as_str().map(refused);
        let req = match method {
            "agent.rename" => {
                let name = params["name"].as_str().unwrap();
                let result = rename_reply(response(&record));
                if let Some(refusal) = refusal {
                    assert_eq!(result, Err(refusal), "{case}");
                } else {
                    let result = result.unwrap();
                    assert_eq!(result.agent.agent_id, agent);
                    assert_eq!(result.agent.name, name);
                    assert_eq!(result.agent.name_version, 3);
                    assert_eq!(result.agent.agent_generation, 3);
                    assert_eq!(result.generation, 8);
                    assert_eq!(result.incarnation, "0123456789abcdef");
                }
                rename(agent, name, key)
            }
            "agent.dispose" => {
                let result = dispose_reply(response(&record));
                if let Some(refusal) = refusal {
                    assert_eq!(result, Err(refusal), "{case}");
                } else {
                    let result = result.unwrap();
                    assert_eq!(
                        result.gone,
                        Gone {
                            at: 700,
                            reason: "deleted".into()
                        }
                    );
                    assert_eq!(Some(result.generation), reply["generation"].as_u64());
                    assert_eq!(result.incarnation, "0123456789abcdef");
                }
                dispose(agent, key)
            }
            other => panic!("unhandled sample: {other}"),
        };
        assert_eq!(req.body(), exact.as_bytes(), "{case}");
        assert_eq!(req.op().module(), "entorhinal");
        checked += 1;
    }
    assert_eq!(checked, 15);
}

#[test]
fn details_avatar_writes_match_all_seven_records() {
    let mut checked = 0;
    for line in WRITES
        .lines()
        .filter(|line| line.contains("\"method\":\"agent.set_avatar\""))
    {
        let record: Value = serde_json::from_str(line.trim().trim_end_matches(',')).unwrap();
        let (_, after) = line.split_once("\"request\":").unwrap();
        let (exact, _) = after.split_once(",\"principal\":").unwrap();
        let params = &record["request"]["params"];
        let case = record["case"].as_str().unwrap();
        let agent = params["agentId"].as_str().unwrap();
        let kind = params["type"].as_str().unwrap();
        let version = params["version"].as_u64().unwrap() as u32;
        let key = params["request_key"].as_str().unwrap();
        let genome = params["genome"].as_str().unwrap();
        let request = if case == "avatar-invalid-genome" {
            // An odd number of hex digits is possible on the wire, but cannot
            // be produced by encoding the bytes the app holds.
            assert!(hex::decode(genome).is_err());
            set_avatar_hex(agent, kind, version, genome, key)
        } else {
            set_avatar(agent, kind, version, &hex::decode(genome).unwrap(), key)
        };
        assert!(
            request.body() == exact.as_bytes(),
            "{case}: request differs from the recording"
        );
        assert_eq!(request.op().module(), "entorhinal");
        let parsed = set_avatar_reply(response(&record));
        if let Some(code) = record["reply"]["code"].as_str() {
            assert!(
                matches!(&parsed, Err(failure) if *failure == refused(code)),
                "{case}: the reply was not decoded as {code}"
            );
        } else {
            let parsed = parsed.unwrap();
            let result = &record["reply"]["result"];
            let returned = &result["avatar"];
            assert_eq!(parsed.generation, result["generation"].as_u64().unwrap());
            assert_eq!(parsed.incarnation, result["incarnation"]);
            assert_eq!(parsed.avatar.wire, returned["type"]);
            assert_eq!(
                u64::from(parsed.avatar.version),
                returned["version"].as_u64().unwrap()
            );
            assert!(hex::encode(&parsed.avatar.genome) == returned["genome"]);
            let mut unapplied = record["reply"].clone();
            unapplied["result"]["applied"] = json!(false);
            assert_eq!(
                set_avatar_reply(Ok(unapplied.to_string().into_bytes())),
                Err(Failure::Unanswered)
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 7);
}

fn sample(file: &str) -> Value {
    serde_json::from_str(file).unwrap()
}

fn assert_request(req: Request, record: &Value) {
    assert_eq!(req.body(), serde_json::to_vec(&record["request"]).unwrap());
    assert_eq!(req.op().module(), Op::CoreAgentDetails.module());
}

macro_rules! persona_pin {
    ($file:literal) => {
        include_str!(concat!(
            "../../../../../fixtures/agent-persona-v1/",
            $file,
            ".json"
        ))
    };
}

#[test]
fn persona_choices_requests_and_replies_match_the_pins() {
    for (file, selectable, current, local) in [
        (persona_pin!("choices-builtin"), &[true][..], Some(0), None),
        (
            persona_pin!("choices-catalog-titles"),
            &[true; 4][..],
            None,
            None,
        ),
        (
            persona_pin!("choices-catalog"),
            &[true, true][..],
            Some(1),
            None,
        ),
        (
            persona_pin!("choices-local"),
            &[true, true, false][..],
            Some(2),
            Some(2),
        ),
        (
            persona_pin!("choices-unready"),
            &[true, false][..],
            Some(1),
            None,
        ),
        (
            persona_pin!("choices-without-agent"),
            &[true, true][..],
            None,
            None,
        ),
    ] {
        let record = sample(file);
        let req = match record["request"]["params"]["agentId"].as_str() {
            Some(agent) => persona_choices(agent),
            None => crate::wire::hire::persona_choices(),
        };
        assert_request(req, &record);
        let choices = persona_choices_reply(response(&record)).unwrap().choices;
        assert_eq!(choices.len(), selectable.len());
        assert_eq!(
            choices
                .iter()
                .enumerate()
                .filter_map(|(at, c)| c.current.then_some(at))
                .collect::<Vec<_>>(),
            current.as_slice()
        );
        for (at, ((choice, wire), selectable)) in choices
            .iter()
            .zip(record["reply"]["result"]["choices"].as_array().unwrap())
            .zip(selectable)
            .enumerate()
        {
            assert_eq!(choice.persona.id, wire["id"]);
            assert_eq!(choice.persona.title, wire["title"]);
            assert_eq!(choice.description, wire["description"]);
            assert_eq!(choice.selectable, *selectable);
            assert_eq!(choice.is_default, (at == 0).then_some(true));
            let expected = if local == Some(at) {
                PersonaSource::Local
            } else if at == 0 {
                PersonaSource::Builtin
            } else {
                PersonaSource::Catalog {
                    package: wire["source"]["package"].as_str().unwrap().into(),
                    version: wire["source"]["version"].as_str().unwrap().into(),
                }
            };
            assert_eq!(choice.persona.source, expected);
        }
    }
}

#[test]
fn persona_set_requests_and_replies_match_the_pins() {
    for (file, apply) in [
        (persona_pin!("set-now"), Some(Apply::Now)),
        (persona_pin!("set-next-refresh"), Some(Apply::NextRefresh)),
        (persona_pin!("set-default"), None),
        (persona_pin!("set-catalog"), None),
        (persona_pin!("set-from-catalog"), None),
        (persona_pin!("refused-apply"), None),
        (persona_pin!("refused-catalog"), Some(Apply::Now)),
        (persona_pin!("refused-hire-in-progress"), None),
    ] {
        let record = sample(file);
        let params = &record["request"]["params"];
        let who = params["agent_id"].as_str().unwrap();
        let to = params["persona"].as_str();
        // The sample exercises restoring the default with a null request;
        // the picker only sends an ID, so only check that sample's reply.
        if let Some(to) = to {
            let req = match apply {
                Some(apply) => set_persona(who, to, apply),
                None => persona_request(who, to, params["apply"].as_str()),
            };
            assert_request(req, &record);
        }
        let result = set_persona_reply(response(&record));
        if let Some(code) = record["reply"]["code"].as_str() {
            assert_eq!(result, Err(Failure::Refused(code.into())));
        } else {
            assert_eq!(
                result.expect("a null persona confirms the default, not an unreadable reply"),
                PersonaChanged {
                    agent_id: who.into(),
                    persona: to.map(str::to_owned),
                    plan_sent: false
                }
            );
        }
    }
}

#[test]
fn open_work_requests_and_replies_match_the_pins() {
    let record = sample(include_str!(
        "../../../../../fixtures/agent-open-work-v1/all-kinds.json"
    ));
    assert_request(open_work("agent_aaaaaaaa"), &record);
    let got = open_work_reply(response(&record)).unwrap();
    assert_eq!(got.total, 7);
    let kinds = [
        WorkKind::ModuleWork,
        WorkKind::Campaign,
        WorkKind::Consult,
        WorkKind::Sidekick,
        WorkKind::DeliveryReview,
        WorkKind::WorkerQuestion,
        WorkKind::Worker,
    ];
    assert_eq!(
        got.open_work.iter().map(|row| row.kind).collect::<Vec<_>>(),
        kinds
    );
    for (row, want) in got
        .open_work
        .iter()
        .zip(record["reply"]["result"]["open_work"].as_array().unwrap())
    {
        assert_eq!(row.id, want["id"]);
        assert_eq!(row.state, want["state"]);
        assert_eq!(row.title, want["title"]);
    }
    let empty = sample(include_str!(
        "../../../../../fixtures/agent-open-work-v1/empty.json"
    ));
    assert_request(open_work("agent_bbbbbbbb"), &empty);
    assert_eq!(
        open_work_reply(response(&empty)).unwrap(),
        OpenWork {
            total: 0,
            open_work: Vec::new()
        }
    );
    let unknown = sample(include_str!(
        "../../../../../fixtures/agent-open-work-v1/unknown-agent.json"
    ));
    assert_request(open_work("agent_cccccccc"), &unknown);
    assert_eq!(
        open_work_reply(response(&unknown)),
        Err(Failure::Refused("agent_not_found".into()))
    );
}

#[test]
fn details_persona_is_optional_and_decodes_both_sources() {
    use crate::wire::details::details;
    for (file, expected) in [
        (
            include_str!("../../../../../fixtures/agent-persona-v1/details-builtin.json"),
            Some(Persona {
                id: "swe-head".into(),
                title: "SWE head".into(),
                source: PersonaSource::Builtin,
            }),
        ),
        (
            include_str!("../../../../../fixtures/agent-persona-v1/details-catalog.json"),
            Some(Persona {
                id: "@example/persona".into(),
                title: "@example/persona".into(),
                source: PersonaSource::Catalog {
                    package: "@example/persona".into(),
                    version: "1.2.3".into(),
                },
            }),
        ),
        (
            include_str!("../../../../../fixtures/agent-details-v1/broca-work.json"),
            None,
        ),
    ] {
        let record = sample(file);
        let (got, _) = details(&response(&record).unwrap()).unwrap();
        assert_eq!(got.persona, expected);
    }
}

/// A change is unsent only with proof that nothing left this app. An error
/// that speaks of the client's last attempt alone is an answer that never
/// came.
#[test]
fn a_change_reads_as_unsent_only_with_proof_that_it_never_left() {
    use crate::wire::{no_link, no_paired_link, withheld};
    for error in [no_link(), no_paired_link(), withheld("the dialog changed")] {
        assert_eq!(rename_reply(Err(error)).unwrap_err(), Failure::Unsent);
    }
    for error in [
        CallError::NotSent("the last attempt never left".into()),
        CallError::OutcomeUnknown("no answer".into()),
    ] {
        assert_eq!(rename_reply(Err(error)).unwrap_err(), Failure::Unanswered);
    }
}
