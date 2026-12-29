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
                PersonaSource::Local {
                    digest: wire["source"]["digest"].as_str().map(str::to_owned),
                }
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
            assert_eq!(
                result,
                Err(PersonaFailure::Other(Failure::Refused(code.into())))
            );
        } else {
            assert_eq!(
                result.expect("a null persona confirms the default, not an unreadable reply"),
                PersonaChanged {
                    agent_id: who.into(),
                    persona: to.map(|to| PersonaTaken::Named(to.into())),
                    plan_sent: false
                }
            );
        }
    }
}

#[test]
fn set_persona_reply_only_takes_a_boolean_true_as_proof_of_storage() {
    // Handwritten refusal bodies for the newer Agent Coordination reply.
    for (proof, expected) in [
        (json!(true), PersonaFailure::Stored),
        (
            json!(false),
            PersonaFailure::Other(Failure::Refused("runner_head_refresh_changed".into())),
        ),
        (
            json!("true"),
            PersonaFailure::Other(Failure::Refused("runner_head_refresh_changed".into())),
        ),
    ] {
        let record = json!({"reply": {
            "code": "runner_head_refresh_changed", "message": "Sending the new plan failed.",
            "detail": {"stored": proof},
        }});
        assert_eq!(set_persona_reply(response(&record)), Err(expected));
    }
}

macro_rules! private_pin {
    ($file:literal) => {
        sample(include_str!(concat!(
            "../../../../../fixtures/agent-persona-v1-hire-app-v1.13/",
            $file,
            ".json"
        )))
    };
}

/// The list names a private persona's exact version, and a change to it sends
/// that name back as it came.
#[test]
fn a_private_choice_is_named_by_the_selector_the_list_gave() {
    let record = private_pin!("choices-local");
    assert_request(persona_choices("agent_bbbbbbbb"), &record);
    let choices = persona_choices_reply(response(&record)).unwrap().choices;
    let served = &record["reply"]["result"]["choices"];
    assert_eq!(choices.len(), 3);
    for (choice, wire) in choices[..2].iter().zip(served.as_array().unwrap()) {
        assert_eq!(choice.selector, None);
        assert_eq!(choice.sent(), Some(wire["id"].clone()));
        assert_eq!(choice.slot(), None);
    }
    let private = &choices[2];
    let digest = served[2]["source"]["digest"].as_str().unwrap();
    assert!(private.selectable && private.current);
    assert_eq!(
        private.persona.source,
        PersonaSource::Local {
            digest: Some(digest.into())
        }
    );
    assert_eq!(private.sent().as_ref(), Some(&served[2]["selector"]));
    assert_eq!(
        private.slot(),
        Some(format!("local:persona-notes@{digest}"))
    );
    // Only a newer service marks the newest version, and a mark that is no
    // yes or no is none.
    assert!(choices.iter().all(|choice| choice.latest.is_none()));
    for (mark, read) in [
        (json!(true), Some(true)),
        (json!(false), Some(false)),
        (json!("yes"), None),
    ] {
        let mut marked = record.clone();
        marked["reply"]["result"]["choices"][2]["latest"] = mark;
        let choices = persona_choices_reply(response(&marked)).unwrap().choices;
        assert_eq!(choices[2].latest, read);
        assert!(choices[2].selectable);
    }
    // A member this app doesn't know goes back with the rest.
    let mut newer = record.clone();
    newer["reply"]["result"]["choices"][2]["selector"]["since"] = json!(3);
    let read = persona_choices_reply(response(&newer)).unwrap().choices;
    assert_eq!(read[2].sent().unwrap()["since"], 3);
}

/// One private choice whose version can't be named is only not selectable;
/// the rest of the list stands.
#[test]
fn a_private_choice_with_no_readable_selector_cannot_be_picked() {
    let record = private_pin!("choices-local");
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut record = record.clone();
        change(&mut record["reply"]["result"]["choices"][2]);
        persona_choices_reply(response(&record)).unwrap().choices
    };
    let digest = "a".repeat(64);
    let changes: [&dyn Fn(&mut Value); 7] = [
        &|choice| drop(choice.as_object_mut().unwrap().remove("selector")),
        &|choice| choice["selector"] = Value::Null,
        &|choice| choice["selector"] = json!("local:persona-notes"),
        &|choice| choice["selector"]["version"] = json!(3),
        &|choice| choice["selector"]["version"] = json!("latest"),
        // Another persona's name, or another version than the choice's own.
        &|choice| choice["selector"]["package"] = json!("local:persona-other"),
        &|choice| choice["selector"]["version"] = json!(digest),
    ];
    for (at, change) in changes.into_iter().enumerate() {
        let choices = changed(change);
        assert_eq!(choices.len(), 3, "{at}");
        assert!(choices[0].selectable && choices[1].selectable, "{at}");
        assert!(!choices[2].selectable, "{at}");
        assert_eq!((choices[2].sent(), choices[2].slot()), (None, None), "{at}");
    }
    // A digest that is no text is left out; the selector still names it.
    let choices = changed(&|choice| choice["source"]["digest"] = json!(7));
    assert!(choices[2].selectable);
    assert_eq!(
        choices[2].persona.digest(),
        choices[2].sent().unwrap()["version"].as_str()
    );
}

/// The answer to a change to a private persona names it by an object, and
/// confirms only the very version that was asked for.
#[test]
fn a_private_persona_change_replays_and_is_confirmed_by_its_version() {
    for (record, apply) in [
        (private_pin!("set-private-now"), Apply::Now),
        (private_pin!("set-private-next-refresh"), Apply::NextRefresh),
    ] {
        let params = &record["request"]["params"];
        let who = params["agent_id"].as_str().unwrap();
        assert_request(set_persona(who, params["persona"].clone(), apply), &record);
        let changed = set_persona_reply(response(&record)).unwrap();
        let served = &record["reply"]["result"]["persona"];
        let text = |key: &str| served[key].as_str().unwrap().to_owned();
        let taken = changed.persona.expect("a private persona");
        let asked = |id: String, digest: Option<String>| Persona {
            title: id.clone(),
            id,
            source: PersonaSource::Local { digest },
        };
        assert!(taken.is(&asked(text("package"), Some(text("version")))));
        assert!(!taken.is(&asked(text("package"), Some("b".repeat(64)))));
        assert!(!taken.is(&asked(text("package"), None)));
        assert!(!taken.is(&asked("local:persona-other".into(), Some(text("version")))));
        assert!(
            !PersonaTaken::Named(text("package"))
                .is(&asked(text("package"), Some(text("version"))))
        );
    }
    let refused = private_pin!("refused-private-digest");
    let params = &refused["request"]["params"];
    assert_request(
        set_persona(
            params["agent_id"].as_str().unwrap(),
            params["persona"].clone(),
            Apply::Now,
        ),
        &refused,
    );
    assert_eq!(
        set_persona_reply(response(&refused)),
        Err(PersonaFailure::Other(Failure::Refused(
            "private_persona_missing".into()
        )))
    );
}

/// A newer service's details name the private persona a Fonso was given as
/// its list does, with the person's own title.
#[test]
fn details_name_a_private_persona_with_its_version() {
    let mut record = sample(persona_pin!("details-catalog"));
    let digest = "c".repeat(64);
    record["reply"]["result"]["persona"] = json!({
        "id": "local:persona-switch-notes",
        "source": {"kind": "local", "digest": digest},
        "title": "Switch Notes",
    });
    let (details, _) =
        crate::wire::details::details(record["reply"].to_string().as_bytes()).unwrap();
    let persona = details.persona.unwrap();
    assert!(persona.is_private());
    assert_eq!(persona.title, "Switch Notes");
    assert_eq!(persona.digest(), Some(digest.as_str()));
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
