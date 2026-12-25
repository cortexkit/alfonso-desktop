use super::*;
use crate::wire::agent_details::{Apply, OpenWork, PersonaSource};
use serde_json::{Value, json};

#[test]
fn details_rows_return_to_rest_on_escape() {
    let mut page = Page::default();
    assert!(!page.escape());
    assert_eq!(
        [NAME, AVATAR, PERSONA, MEMORY],
        ["Name", "Avatar", "Persona", "Memory"]
    );
    page = Page::Rename(Rename::default());
    assert!(page.escape());
    assert!(matches!(page, Page::Rows));
    assert_eq!(persona_title(None), None);
}

#[test]
fn details_rename_checks_length_and_retries_only_the_frozen_change() {
    let mut rename = Rename::default();
    for bad in ["", "  ", &"ë".repeat(25)] {
        assert!(
            rename
                .request("one", bad, || panic!("invalid field"))
                .is_none()
        );
    }
    assert!(Rename::valid(&"ë".repeat(24)));
    let (operation, sent) = rename
        .request("one", "New name", || "first".into())
        .unwrap();
    assert_eq!(operation.kind, "agent.rename");
    assert_eq!(operation.target, "one");
    assert_eq!(
        operation.choice,
        r#"{"method":"agent.rename","params":{"agent_id":"one","name":"New name","request_key":"first"}}"#
    );
    rename.start("New name", sent.clone());
    assert!(
        rename
            .request("one", "New name", || panic!("already sent"))
            .is_none()
    );
    assert_eq!(rename.finish(&sent, Err(Failure::Unanswered)), Some(false));
    assert_eq!(rename.note("New name"), (UNANSWERED, true));
    assert_eq!(rename.button("New name"), TRY_AGAIN);
    assert_eq!(
        rename
            .request("one", "New name", || panic!("retry key replaced"))
            .unwrap()
            .1,
        sent
    );
    rename.edited("Another name");
    let (_, changed) = rename
        .request("one", "Another name", || "second".into())
        .unwrap();
    assert_eq!(changed, wire::rename("one", "Another name", "second"));
    let (_, went_back) = rename
        .request("one", "New name", || "third".into())
        .unwrap();
    assert_eq!(went_back, wire::rename("one", "New name", "third"));
}

#[test]
fn persona_choices_start_before_entry_and_stay_for_the_opening() {
    let record: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1/choices-builtin.json"
    ))
    .unwrap();
    let read =
        wire::persona_choices_reply(Ok(serde_json::to_vec(&record["reply"]).unwrap())).unwrap();
    let mut held = ChoiceRead::default();
    assert!(
        held.start(false),
        "Details must start the read before picker entry"
    );
    assert!(matches!(held.enter().choices, Reading::InFlight));
    assert!(!held.start(true));
    held.finish(Ok(read));
    for _ in 0..2 {
        assert_eq!(held.enter().rows().count(), 1);
        assert!(!held.start(true));
    }

    let mut refused = ChoiceRead::default();
    assert!(refused.start(false));
    refused.finish(Err(Failure::Unanswered));
    assert!(!refused.due(), "failure does not start a reread");
    assert!(matches!(refused.enter().choices, Reading::Queued));
    assert!(refused.start(true));
    refused.finish(Err(Failure::Unanswered));
    assert!(matches!(refused.enter().choices, Reading::Failed));
    assert!(
        !refused.due(),
        "picker entry retries a failed early read only once"
    );
}

#[test]
fn persona_search_and_actions_use_read_choices_and_the_exact_apply() {
    let record: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1/choices-catalog.json"
    ))
    .unwrap();
    let read =
        wire::persona_choices_reply(Ok(serde_json::to_vec(&record["reply"]).unwrap())).unwrap();
    let rows = &record["reply"]["result"]["choices"];
    let mut browser = Browser::default();
    browser.finish_read(Ok(read), "");
    assert_eq!(browser.picked().unwrap().persona.id, rows[1]["id"]);
    assert!(!browser.actions());
    assert_eq!(
        browser.rows().last().unwrap().spoken(),
        format!("{}, In use", rows[1]["title"].as_str().unwrap())
    );
    browser.find("EnGiNeErInG");
    assert_eq!(browser.rows().count(), 1);
    assert_eq!(browser.picked().unwrap().persona.title, "SWE head");
    assert_eq!(
        persona_facts(&browser.picked().unwrap().persona),
        vec![("Publisher", "CortexKit"), ("Source", "Built in")]
    );
    for (apply, label, value) in [
        (Apply::Now, "Change now", "now"),
        (
            Apply::NextRefresh,
            "Change at its next refresh",
            "next_refresh",
        ),
    ] {
        assert_eq!(browser.button(apply), label);
        let (op, req, to) = browser.request("one", apply).unwrap();
        assert_eq!(op.kind, "agent.set_persona");
        assert_eq!(op.target, "one");
        assert_eq!(
            serde_json::from_str::<Value>(&op.choice).unwrap(),
            json!({"method":"agent.set_persona","params":{"agent_id":"one","persona":"swe-head","apply":value}})
        );
        assert_eq!(op.choice.as_bytes(), req.body());
        assert_eq!(to.source, PersonaSource::Builtin);
    }
    browser.find("not present");
    assert_eq!(browser.rows().count(), 0);
    assert!(!browser.actions());
}

#[test]
fn details_persona_picker_can_switch_to_a_selectable_catalog_row() {
    let choices: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1/choices-catalog.json"
    ))
    .unwrap();
    let set: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1/set-catalog.json"
    ))
    .unwrap();
    let mut read =
        wire::persona_choices_reply(Ok(choices["reply"].to_string().into_bytes())).unwrap();
    // The sample lists the installed Catalog persona already in use. Start
    // on a built-in instead so that picking it would change the persona.
    read.choices[0].current = true;
    let mut sampled_request = set["request"].clone();
    let picked_id = sampled_request["params"]["persona"].as_str().unwrap();
    let at = read
        .choices
        .iter()
        .position(|choice| choice.persona.id == picked_id)
        .unwrap();
    read.choices[at].current = false;
    let agent = sampled_request["params"]["agent_id"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut browser = Browser::default();
    browser.finish_read(Ok(read), "");
    assert!(browser.pick(at));
    for (apply, recorded) in [
        (
            Apply::Now,
            include_str!("../../../../../fixtures/agent-persona-v1/set-now.json"),
        ),
        (
            Apply::NextRefresh,
            include_str!("../../../../../fixtures/agent-persona-v1/set-next-refresh.json"),
        ),
    ] {
        let (operation, request, _) = browser
            .request(&agent, apply)
            .expect("a selectable installed Catalog persona can be applied");
        let recorded: Value = serde_json::from_str(recorded).unwrap();
        sampled_request["params"]["apply"] = recorded["request"]["params"]["apply"].clone();
        sampled_request.sort_all_objects();
        assert_eq!(
            request.body(),
            serde_json::to_vec(&sampled_request).unwrap()
        );
        assert_eq!(operation.choice.as_bytes(), request.body());
    }
}

#[test]
fn details_persona_picker_shows_the_pinned_catalog_and_hire_refusals() {
    for (sample, words) in [
        (
            include_str!("../../../../../fixtures/agent-persona-v1/refused-catalog.json"),
            "That persona isn't available on this computer. Pick another.",
        ),
        (
            include_str!("../../../../../fixtures/agent-persona-v1/refused-hire-in-progress.json"),
            "This Fonso is still being set up. Try again in a moment.",
        ),
    ] {
        let sample: Value = serde_json::from_str(sample).unwrap();
        let refused = subc_client_rs::CallError::Module(
            serde_json::from_value(sample["reply"].clone()).unwrap(),
        );
        let mut browser = Browser::default();
        browser.start(Apply::Now);
        browser.finish(wire::set_persona_reply(Err(refused)).map(|_| ()));
        assert_eq!(
            browser.note(Apply::Now, "this computer").as_deref(),
            Some(words)
        );
        assert_eq!(
            browser.note(Apply::Now, "Workshop"),
            Some(words.replace("this computer", "Workshop"))
        );
        assert_eq!(browser.note(Apply::NextRefresh, "Workshop"), None);
    }
}

#[test]
fn details_memory_uses_project_pack_words_and_distinguishes_absence() {
    macro_rules! pin {
        ($state:literal) => {
            include_str!(concat!(
                "../../../../../fixtures/memory-pack-v1/project-pack-",
                $state,
                ".json"
            ))
        };
    }
    // A pack Entorhinal records is the pack shown, whatever Magic Context
    // says of the chat.
    let chosen = sample_meta(CHOSEN, |_| {});
    for (file, title, detail, note) in [
        (
            pin!("set-missing"),
            "@example/project-memory",
            "@example/project-memory 1.0.0",
            Some("Its files aren't on this computer."),
        ),
        (
            pin!("set-local"),
            "@example/project-memory",
            "@example/project-memory 1.0.0",
            None,
        ),
        (
            pin!("set-blocked"),
            "@example/project-memory",
            "@example/project-memory 1.0.0",
            Some("This version is blocked."),
        ),
    ] {
        for chat in [ChatPack::Reading, ChatPack::of(Some(&chosen))] {
            let Memory::Pack { words, project } = memory(
                true,
                Some("Atlas"),
                &Reading::Read(project_pack(file)),
                chat,
            ) else {
                panic!("missing pack words")
            };
            assert_eq!(
                (words.title.as_str(), words.detail.as_deref(), words.note),
                (title, Some(detail), note)
            );
            assert_eq!(
                project.as_deref(),
                Some("The memory pack of its project, Atlas.")
            );
        }
    }
    assert!(matches!(
        memory(false, None, &Reading::Queued, ChatPack::Reading),
        Memory::Notice("This Fonso has no project, so it has no project memory pack.")
    ));
    assert!(matches!(
        memory(
            true,
            Some("Atlas"),
            &Reading::Failed,
            ChatPack::of(Some(&chosen))
        ),
        Memory::Notice("The memory pack can't be read right now.")
    ));
    assert!(matches!(
        memory(
            true,
            Some("Atlas"),
            &Reading::InFlight,
            ChatPack::of(Some(&chosen))
        ),
        Memory::Notice(READING_PACK)
    ));
}

const UNSET: &str = include_str!("../../../../../fixtures/memory-pack-v1/project-pack-unset.json");
const PLAIN_META: &str = include_str!("../../../../../fixtures/mc-app-read-samples-v26/meta.json");
const CHOSEN: &str =
    include_str!("../../../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-chosen.json");
const UNRESOLVED: &str = include_str!(
    "../../../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-unresolved.json"
);
const CONFLICT: &str =
    include_str!("../../../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-conflict.json");
const BLOCKED: &str =
    include_str!("../../../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-blocked.json");
const UNAVAILABLE: &str = include_str!(
    "../../../../../fixtures/mc-app-read-samples-v26/meta-memory-pack-unavailable.json"
);

/// Entorhinal's pack read from its pinned record.
fn project_pack(record: &str) -> PackRead {
    let record: Value = serde_json::from_str(record).unwrap();
    crate::wire::projects::pack(
        &serde_json::to_vec(&json!({"result": record[0]["reply"]["result"]["project_pack"]}))
            .unwrap(),
    )
    .unwrap()
}

/// Magic Context's meta row from its pinned sample, after `edit` changes the
/// row as sent.
fn sample_meta(sample: &str, edit: impl FnOnce(&mut Value)) -> Result<Meta, String> {
    let mut sample: Value = serde_json::from_str(sample).unwrap();
    edit(&mut sample["response"]["result"]["row"]);
    let body = serde_json::to_vec(&sample["response"]).unwrap();
    crate::wire::context::meta(&crate::wire::context::result_of(&body).unwrap())
}

/// The lines the Memory row shows, in order.
fn lines(memory: Memory) -> Vec<String> {
    match memory {
        Memory::Notice(notice) => vec![notice.into()],
        Memory::Pack { words, project } => std::iter::once(words.title)
            .chain(words.detail)
            .chain(words.note.map(Into::into))
            .chain(project)
            .collect(),
    }
}

/// When Entorhinal records no pack for the project, Magic Context keeps the
/// project's memories with a pack it picks, and the row says what the
/// Alfonso's own chat's meta row names, never "None".
#[test]
fn details_memory_with_no_recorded_pack_says_what_magic_context_uses() {
    let unset = Reading::Read(project_pack(UNSET));
    assert!(matches!(&unset, Reading::Read(read) if read.state == PackState::Unset));
    let row = |meta: Option<&Result<Meta, String>>| {
        lines(memory(true, Some("Atlas"), &unset, ChatPack::of(meta)))
    };
    let said = |sample: &str| row(Some(&sample_meta(sample, |_| {})));
    const PROJECT: &str = "Its project is Atlas.";
    const NOT_IN_USE: &str = "No memory pack in use";
    assert_eq!(
        said(CHOSEN),
        [
            "Built-in memory",
            "Magic Context keeps this project's memories with its built-in pack for software projects. No other pack is set.",
            PROJECT,
        ]
    );
    assert_eq!(
        said(UNRESOLVED),
        [
            "No memory pack for this kind of project",
            "Saved memories stay and can be searched. New ones are not saved until a pack for this kind of project is installed.",
            PROJECT,
        ]
    );
    // A refused pack's reason is Magic Context's sentence as it sent it.
    assert_eq!(
        said(CONFLICT),
        [
            NOT_IN_USE,
            "More than one memory pack claims this session",
            PROJECT
        ]
    );
    assert_eq!(
        said(BLOCKED),
        [NOT_IN_USE, "This session's memory pack is blocked", PROJECT]
    );
    assert_eq!(
        said(UNAVAILABLE),
        [
            NOT_IN_USE,
            "This session's memory pack is not on this computer",
            PROJECT
        ]
    );
    // Another chosen pack is named, with nothing under its name.
    let other = sample_meta(CHOSEN, |row| {
        row["memory_packs"]["project"]["name"] = "@example/project-memory".into();
    });
    assert_eq!(row(Some(&other)), ["@example/project-memory", PROJECT]);
    // A state this app doesn't know is a refused pack, with its reason.
    let unknown = sample_meta(CONFLICT, |row| {
        row["memory_packs"]["project"]["state"] = "paused".into();
    });
    assert_eq!(
        row(Some(&unknown)),
        [
            NOT_IN_USE,
            "More than one memory pack claims this session",
            PROJECT
        ]
    );
    let unknown = sample_meta(CONFLICT, |row| {
        row["memory_packs"]["project"] = json!({"state": "paused"});
    });
    assert_eq!(row(Some(&unknown)), [NOT_IN_USE, PROJECT]);

    // Until the chat's meta row is read, the row says it is reading.
    assert_eq!(row(None), [READING_PACK]);
    // Magic Context unreachable, a Magic Context that doesn't report the
    // pack, one that reports none for the project, and a chosen pack it
    // doesn't name: the row says it hasn't said, and never "None".
    let unnamed = sample_meta(CHOSEN, |row| {
        row["memory_packs"]["project"]
            .as_object_mut()
            .unwrap()
            .remove("name");
    });
    let no_project = sample_meta(CHOSEN, |row| row["memory_packs"] = json!({}));
    for meta in [
        Err("Context and Memory Manager can't be reached.".to_owned()),
        sample_meta(PLAIN_META, |_| {}),
        no_project,
        unnamed,
    ] {
        assert_eq!(row(Some(&meta)), [PACK_UNSAID]);
    }
}

#[test]
fn details_prompt_refusal_words_share_the_pinned_busy_outcome() {
    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects-place-v1/project-writes.json"
    ))
    .unwrap();
    let busy = records
        .iter()
        .find(|r| r["case"] == "register-prompt-busy")
        .unwrap();
    let code = busy["reply"]["code"].as_str().unwrap();
    let from_project = crate::wire::projects::write_reply(
        crate::wire::Op::ProjectRegister,
        Err(subc_client_rs::CallError::Module(
            serde_json::from_value(busy["reply"].clone()).unwrap(),
        )),
    )
    .unwrap_err();
    assert_eq!(
        from_project.words(),
        "Another confirmation is still open. Answer it, then try again."
    );
    assert_eq!(
        refusal(&Failure::Refused(code.into()), false),
        from_project.words()
    );
    for (code, words, prefrontal) in [
        (
            "operator_declined",
            "Not confirmed, so nothing was changed.",
            false,
        ),
        (
            "operator_presence_unavailable",
            crate::wire::projects::presence_words("operator_presence_unavailable").unwrap(),
            false,
        ),
        (
            "name_conflict",
            "Another Fonso in this workspace already has that name.",
            false,
        ),
        (
            "invalid_name",
            "That name isn't allowed. Enter a different name.",
            false,
        ),
        ("unknown_agent", "This Fonso couldn't be found.", false),
        ("gone", "This Fonso has already been retired.", false),
        (
            "write_not_permitted",
            "This change isn't allowed from here.",
            false,
        ),
        (
            "operator_approval_stale",
            "What you confirmed has changed. Check it and try again.",
            false,
        ),
        (
            "invalid_request",
            "When to change the persona wasn't accepted.",
            true,
        ),
        (
            "future",
            "Agent Coordination refused the change, so nothing was changed.",
            true,
        ),
        (
            "future",
            "Fonsos and Projects refused the change, so nothing was changed.",
            false,
        ),
    ] {
        assert_eq!(refusal(&Failure::Refused(code.into()), prefrontal), words);
    }
}

#[test]
fn open_work_retirement_checks_once_at_three_seconds_and_only_again_on_press() {
    let mut retire = Retirement::default();
    let now = std::time::Instant::now();
    let (op, req) = retire.request("one", true, || "key".into()).unwrap();
    assert_eq!(op.kind, "agent.dispose");
    assert_eq!(op.target, "one");
    assert_eq!(
        op.choice,
        r#"{"method":"agent.dispose","params":{"agent_id":"one","request_key":"key"}}"#
    );
    retire.start(req.clone());
    assert!(retire.sent());
    let reply = wire::dispose_reply(Ok(br#"{"result":{"generation":11,"gone":{"at":700,"reason":"deleted"},"incarnation":"0123456789abcdef"}}"#.to_vec()));
    assert!(retire.finish(&req, reply, now));
    assert!(!retire.start_check(now + std::time::Duration::from_millis(2999)));
    assert!(retire.start_check(now + CHECK_AFTER));
    assert!(!retire.start_check(now + CHECK_AFTER));
    assert!(retire.finish_check(Ok(OpenWork {
        total: 3,
        open_work: Vec::new()
    })));
    assert!(!retire.start_check(now + CHECK_AFTER * 2));
    assert!(retire.check_again());
    assert!(retire.start_check(now + CHECK_AFTER * 2));
    let unknown: serde_json::Value =
        serde_json::from_str(fixture!("agent-open-work-v1/unknown-agent.json")).unwrap();
    let reply = wire::open_work_reply(Ok(serde_json::to_vec(&unknown["reply"]).unwrap()));
    assert!(retire.finish_check(reply));
    assert_eq!(
        retire.result(),
        &RetireResult::Retired(Cleanup::Check(Reading::Failed))
    );
    assert!(retire.check_again());
    assert!(retire.start_check(now + CHECK_AFTER * 3));
    assert!(retire.finish_check(Ok(OpenWork {
        total: 0,
        open_work: Vec::new()
    })));
    assert!(!retire.check_again());
}

#[test]
fn open_work_counts_the_total_and_does_not_call_unknown_empty() {
    let read = |total| {
        Reading::Read(OpenWork {
            total,
            open_work: Vec::new(),
        })
    };
    let line = |words: &str, outcome| OpenLine {
        words: words.into(),
        outcome,
    };
    assert!(open_lines(&read(0), Some(0), false).is_empty());
    assert_eq!(open_lines(&read(0), None, false), [line(ASKS_FAILED, None)]);
    for unknown in [Reading::Queued, Reading::InFlight, Reading::Failed] {
        assert_eq!(
            open_lines(&unknown, Some(0), false),
            [line(WORK_FAILED, None)]
        );
    }
    assert_eq!(
        open_lines(&read(1), Some(1), false),
        [
            line("1 piece of delegated work is open", Some("cancelled")),
            line("1 ask waits on you", Some("withdrawn")),
        ]
    );
    assert_eq!(
        open_lines(&read(72), Some(2), true),
        [
            line("72 pieces of delegated work are open", Some("cancelled")),
            line("2 asks wait on you", Some("withdrawn")),
            line("1 chat is open", Some("ended")),
        ]
    );
}

#[test]
fn details_subtitle_uses_each_held_fact_and_omits_each_missing_one() {
    let (space, host, harness) = (Some("Bakehouse"), Some("mac-garden"), Some("OpenCode"));
    assert_eq!(
        subtitle(space, host, harness),
        "A Fonso in the Bakehouse workspace · lives on mac-garden · OpenCode"
    );
    assert_eq!(
        subtitle(None, host, harness),
        "A Fonso · lives on mac-garden · OpenCode"
    );
    assert_eq!(
        subtitle(space, None, harness),
        "A Fonso in the Bakehouse workspace · OpenCode"
    );
    assert_eq!(
        subtitle(space, host, None),
        "A Fonso in the Bakehouse workspace · lives on mac-garden"
    );
    assert_eq!(subtitle(None, None, Some("")), "A Fonso");
    // The harness arrives as Prefrontal's id for it and is shown by the name
    // a person knows, as the rail shows it.
    assert_eq!(
        subtitle(None, None, Some("opencode2")),
        "A Fonso · OpenCode 2"
    );
}

#[test]
fn details_home_name_requires_a_placement_fact() {
    let mut agent = crate::model::Model::sample(0).agents.remove(0);
    assert_eq!(home_computer(&agent, Some("Studio")), None);
    agent.place = Some(crate::model::Place {
        agent_id: agent.id.clone(),
        status: "held_here".into(),
        holder_name: None,
        holder_box: None,
        archive_id: None,
        archived_on: None,
        archived_on_name: None,
        stale: false,
        moving: None,
    });
    assert_eq!(home_computer(&agent, None), None);
    assert_eq!(home_computer(&agent, Some("Studio")), Some("Studio"));
    agent.place.as_mut().unwrap().status = "held_elsewhere".into();
    assert_eq!(home_computer(&agent, Some("Studio")), None);
    agent.place.as_mut().unwrap().holder_name = Some("Workshop".into());
    assert_eq!(home_computer(&agent, Some("Studio")), Some("Workshop"));
    // A session seen on this computer is no claim: no computer is named.
    let place = agent.place.as_mut().unwrap();
    place.status = "unclaimed".into();
    place.holder_name = None;
    assert!(!agent.harness.is_empty());
    assert_eq!(home_computer(&agent, Some("Studio")), None);
}

#[test]
fn details_persona_second_line_describes_its_source() {
    let mut persona = Persona {
        id: "one".into(),
        title: "A persona".into(),
        source: PersonaSource::Builtin,
    };
    assert_eq!(
        persona_subtitle(Some(&persona)).as_deref(),
        Some("Built in")
    );
    persona.source = PersonaSource::Catalog {
        package: "@example/persona".into(),
        version: "1.2.3".into(),
    };
    assert_eq!(
        persona_subtitle(Some(&persona)).as_deref(),
        Some("@example/persona 1.2.3")
    );
    persona.source = PersonaSource::Local;
    assert_eq!(
        persona_subtitle(Some(&persona)).as_deref(),
        Some("Written for this workspace")
    );
    persona.source = PersonaSource::Unknown;
    assert_eq!(persona_subtitle(Some(&persona)), None);
    assert_eq!(persona_subtitle(None), None);
}

/// What a row says after each of `failures`, which `press` takes as the
/// answer to one press on it.
fn said_after(failures: &[Failure], mut press: impl FnMut(Failure) -> String) -> Vec<String> {
    failures.iter().cloned().map(&mut press).collect()
}

/// A change this app never sent says so. One pressed again after a change
/// that may have arrived says nothing sure of that one, so the row still
/// says that the change may have been made.
#[test]
fn an_unsent_change_says_so_unless_an_earlier_one_may_have_arrived() {
    use Failure::{Unanswered, Unsent};
    let choices: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/agent-persona-v1/choices-catalog.json"
    ))
    .unwrap();
    for (failures, words) in [
        (vec![Unsent, Unsent], [NOT_SENT; 2]),
        (vec![Unanswered, Unsent], [UNANSWERED; 2]),
        (vec![Unsent, Unanswered], [NOT_SENT, UNANSWERED]),
    ] {
        let keys = std::cell::Cell::new(0);
        let key = || {
            keys.set(keys.get() + 1);
            format!("key-{}", keys.get())
        };
        let mut first = None;
        let mut same = |request: &Request| {
            assert_eq!(first.get_or_insert_with(|| request.clone()), request);
        };

        let mut rename = Rename::default();
        let said = said_after(&failures, |failure| {
            let (_, request) = rename.request("one", "New name", key).unwrap();
            same(&request);
            rename.start("New name", request.clone());
            assert_eq!(rename.finish(&request, Err(failure)), Some(false));
            assert_eq!(rename.button("New name"), TRY_AGAIN);
            rename.note("New name").0.to_owned()
        });
        assert_eq!(said, words, "Rename after {failures:?}");

        let mut purpose = Purpose::default();
        let said = said_after(&failures, |failure| {
            let (_, request) = purpose.request("one", "Triage", true).unwrap();
            purpose.start("Triage", request.clone());
            assert_eq!(purpose.finish(&request, Err(failure)), None);
            assert_eq!(purpose.button("Triage"), TRY_AGAIN);
            purpose.note("one", "Triage", true).unwrap().0.to_owned()
        });
        assert_eq!(said, words, "Purpose after {failures:?}");

        let mut browser = Browser::default();
        let read = wire::persona_choices_reply(Ok(serde_json::to_vec(&choices["reply"]).unwrap()))
            .unwrap();
        browser.finish_read(Ok(read), "");
        browser.find("engineering");
        let said = said_after(&failures, |failure| {
            assert!(browser.request("one", Apply::Now).is_some());
            browser.start(Apply::Now);
            browser.finish(Err(failure));
            assert_eq!(browser.button(Apply::Now), TRY_AGAIN);
            browser.note(Apply::Now, "this computer").unwrap()
        });
        assert_eq!(said, words, "Persona after {failures:?}");

        let mut first = None;
        let mut retire = Retirement::default();
        let said = said_after(&failures, |failure| {
            let (_, request) = retire
                .request("one", true, || format!("retire-{failure:?}"))
                .unwrap();
            assert_eq!(first.get_or_insert_with(|| request.clone()), &request);
            retire.start(request.clone());
            assert!(retire.finish(&request, Err(failure), std::time::Instant::now()));
            assert_eq!(retire.button("One"), TRY_AGAIN);
            retire.note().unwrap().to_owned()
        });
        assert_eq!(said, words, "Retire after {failures:?}");
    }
}
