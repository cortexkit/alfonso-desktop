use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::wire::harness_switch::{End, Followed, Step, Stopped, status_reply};

const NOW: i64 = 1_700_000_000_000;

fn sample(name: &str) -> Value {
    let path = format!(
        "{}/../../fixtures/harness-switch-app-v1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A pinned status record, read as the app reads Prefrontal's live reply.
fn record(name: &str) -> Switch {
    let body = json!({"result": sample(name)["replies"][0]});
    status_reply(Ok(body.to_string().into_bytes()))
        .unwrap()
        .unwrap()
}

fn opus() -> ModelRef {
    ModelRef {
        provider: "anthropic".into(),
        model: "claude-opus-5-5".into(),
    }
}

fn choices(models: &[(&str, &str)]) -> Choices {
    let models: Vec<Value> = models
        .iter()
        .map(|(provider, model)| {
            json!({"provider": provider, "model": model, "service_tiers": ["standard"]})
        })
        .collect();
    serde_json::from_value(
        json!({"catalog_version": "41", "runner_module": "thalamus-harness", "models": models}),
    )
    .unwrap()
}

/// A record moving Clio to Claude Code with Claude Opus 5.5, from Agent
/// Coordination's pinned record.
fn story(state: State, steps: &[(StepName, StepState)]) -> Switch {
    let mut record = record("status-check.json");
    record.to = End {
        harness: CLAUDE_CODE.into(),
        model: Some(opus()),
    };
    record.state = state;
    record.step = None;
    record.steps = steps
        .iter()
        .map(|(name, state)| Step {
            name: name.clone(),
            state: state.clone(),
            until_ms: None,
            figures: None,
            why: None,
            blocker: None,
        })
        .collect();
    record
}

pub(super) fn row<'a>(
    record: Option<&'a Switch>,
    presses: &'a Presses,
    names: &'a Names,
) -> Row<'a> {
    Row {
        name: "Clio",
        harness: OPENCODE,
        model: None,
        record,
        started: None,
        presses,
        names,
        now: NOW,
        zone: Zone::Utc,
    }
}

/// The model lists a dialog wants for an Alfonso on `from` by the app's
/// own rule, before any is read.
fn lists_for(from: &str) -> DestinationLists {
    let mut lists = DestinationLists::default();
    lists.want(&fixed_tiles(from));
    lists
}

/// The choice by the app's own rule, as for a Prefrontal older than its
/// list of targets.
fn chooser_on(from: &str, current: Option<ModelRef>, lists: &mut DestinationLists) -> Chooser {
    Chooser::new(fixed_tiles(from), current, lists)
}

/// The harnesses whose lists are read now.
fn reads(lists: &mut DestinationLists) -> Vec<String> {
    lists.start_reads().map(|(harness, _)| harness).collect()
}

#[test]
fn a_move_starts_only_from_opencode_or_claude_code_and_never_to_itself() {
    let tile_names = |from: &str| -> Vec<(String, Option<&str>)> {
        fixed_tiles(from)
            .iter()
            .map(|tile| (tile.name(), tile.line))
            .collect()
    };
    assert_eq!(
        tile_names(OPENCODE),
        [
            ("Claude Code".into(), Some("Anthropic models")),
            ("Model Runner".into(), Some("Every model"))
        ]
    );
    assert_eq!(
        tile_names(CLAUDE_CODE),
        [
            ("OpenCode 2".into(), Some("Models from many providers")),
            ("Model Runner".into(), Some("Every model"))
        ]
    );
    assert!(fixed_tiles(MODEL_RUNNER).is_empty());
    assert!(fixed_tiles("pi").is_empty());
    let mut lists = lists_for(MODEL_RUNNER);
    assert!(!lists.due());
    assert!(chooser_on(MODEL_RUNNER, None, &mut lists).tile().is_none());
}

#[test]
fn the_sentence_says_what_the_move_does() {
    assert_eq!(
        sentence("Clio", CLAUDE_CODE, "Claude Opus 5.5"),
        "Clio pauses while its whole history moves to a new chat on Claude Code with Claude \
         Opus 5.5. Its memory goes with it. Then it carries on there. Messages you send \
         meanwhile wait and arrive afterwards. A second move brings it back."
    );
    assert_eq!(
        sentence("Clio", MODEL_RUNNER, "GPT-6.2 Sol"),
        "Clio pauses while its whole history moves to a new chat on Model Runner with GPT-6.2 \
         Sol. Its memory goes with it. Then it carries on there. Messages you send meanwhile wait \
         and arrive afterwards. It can\u{2019}t move off Model Runner yet."
    );
    assert!(
        sentence("Clio", ANTIGRAVITY, "Gemini 3.5 Pro")
            .ends_with("It can\u{2019}t move off Antigravity yet."),
        "no runner exports a chat off Antigravity yet"
    );
}

fn refusal(body: &Value) -> StartFailure {
    let refusal = serde_json::from_value(body.clone()).unwrap();
    wire::start_reply(Err(CallError::Module(refusal))).unwrap_err()
}

fn refusal_words(failure: &StartFailure) -> String {
    start_refusal(failure, "Clio", CLAUDE_CODE, "Claude Opus 5.5")
}

#[test]
fn each_refusal_reads_in_the_apps_words() {
    for (code, expected) in [
        (
            "agent_moving",
            "Clio is moving to another computer. Try again once it\u{2019}s there.",
        ),
        ("agent_archived", "Clio is archived."),
        (
            "switch_in_progress",
            "Clio is already moving to another harness.",
        ),
        ("same_harness", "Clio already runs on Claude Code."),
        (
            "harness_unsupported",
            "Clio can\u{2019}t move to Claude Code from here.",
        ),
        (
            "model_not_served",
            "Claude Code doesn\u{2019}t offer Claude Opus 5.5.",
        ),
        (
            "move_unavailable",
            "Moving to another harness isn\u{2019}t ready on this computer yet.",
        ),
        (
            "move_check_unavailable",
            "The move couldn\u{2019}t be checked just now. Try again in a moment.",
        ),
        (
            "store_unavailable",
            "The computer couldn\u{2019}t start the move just now. Try again in a moment.",
        ),
        ("agent_unknown", "Clio isn\u{2019}t on this computer."),
        ("invalid_params", "The move couldn\u{2019}t start."),
        ("a_code_from_later", "The move couldn\u{2019}t start."),
    ] {
        let failure = StartFailure::Other(Failure::Refused(code.into()));
        assert_eq!(refusal_words(&failure), expected, "{code}");
    }
    // Every start refusal Prefrontal pinned has words of its own or the
    // plain fallback, never Prefrontal's message.
    for file in [
        "start-agent-archived.json",
        "start-move-unavailable.json",
        "start-store-unavailable.json",
    ] {
        let reply = &sample(file)["replies"][0];
        let shown = refusal_words(&refusal(reply));
        assert_ne!(shown, reply["message"].as_str().unwrap());
    }
}

#[test]
fn pinned_move_unavailable_names_each_module_once_in_reply_order() {
    let sample = sample("start-move-unavailable.json");
    assert_eq!(
        refusal_words(&refusal(&sample["replies"][0])),
        "The move can’t start: Third-Party Harnesses, Context and Memory Manager and Agent \
         Foundational Toolkit aren’t ready for it on this computer."
    );
}

#[test]
fn retryable_move_unavailable_names_one_module_and_suggests_retrying() {
    let reply = json!({
        "code": "move_unavailable",
        "message": "no move",
        "detail": {
            "missing": [{"module": "aft", "operation": "agent_data.copy_session"}],
            "retryable": true
        }
    });
    assert_eq!(
        refusal_words(&refusal(&reply)),
        "The move can’t start: Agent Foundational Toolkit isn’t ready for it on this computer. \
         Try again in a moment."
    );
}

#[test]
fn move_unavailable_names_two_modules_even_when_one_is_unknown() {
    let reply = json!({
        "code": "move_unavailable",
        "message": "no move",
        "detail": {
            "missing": [
                {"module": "new-module", "operation": "move.check"},
                {"module": "aft", "operation": "agent_data.copy_session"}
            ],
            "retryable": false
        }
    });
    assert_eq!(
        refusal_words(&refusal(&reply)),
        "The move can’t start: new-module and Agent Foundational Toolkit aren’t ready for it \
         on this computer."
    );
}

#[test]
fn move_unavailable_without_usable_detail_keeps_the_old_line() {
    let without_detail = json!({"code": "move_unavailable", "message": "no move"});
    let expected = "Moving to another harness isn’t ready on this computer yet.";
    assert_eq!(refusal_words(&refusal(&without_detail)), expected);
    for detail in [
        json!({"missing": [{"module": "aft"}], "retryable": true}),
        json!({"missing": [], "retryable": true}),
    ] {
        let mut reply = without_detail.clone();
        reply["detail"] = detail;
        assert_eq!(refusal_words(&refusal(&reply)), expected);
    }
}

#[test]
fn one_opening_reads_all_destinations_and_only_a_pending_list_shows_the_notice() {
    let mut lists = lists_for(OPENCODE);
    assert!(lists.due());
    assert_eq!(reads(&mut lists), [CLAUDE_CODE, MODEL_RUNNER]);
    assert!(!lists.due());

    let models = [("anthropic", "claude-opus-5-5")];
    assert!(lists.finish_read(CLAUDE_CODE, Ok(choices(&models))));
    let mut chooser = chooser_on(OPENCODE, Some(opus()), &mut lists);
    assert_eq!(chooser.notice(), None, "only the other list is pending");
    assert!(chooser.request("desk").is_some());
    assert!(chooser.pick_tile(1, &mut lists));
    assert_eq!(chooser.notice(), Some((READING_MODELS, false)));
    assert!(chooser.request("desk").is_none(), "nothing to send yet");

    assert!(lists.finish_read(MODEL_RUNNER, Ok(choices(&models))));
    chooser.list_changed(MODEL_RUNNER, &lists);
    assert_eq!(chooser.notice(), None);
    assert_eq!(chooser.model(), Some(&opus()));
    assert!(chooser.pick_tile(0, &mut lists));
    assert_eq!(chooser.notice(), None);
    assert_eq!(
        lists.start_reads().next(),
        None,
        "picking tiles queues nothing"
    );

    let reopened = chooser_on(OPENCODE, None, &mut lists);
    assert_eq!(reopened.notice(), None);
    assert_eq!(lists.start_reads().next(), None, "reopening queues nothing");
}

#[test]
fn a_pick_retries_a_failed_early_read_once_per_destination() {
    let mut lists = lists_for(CLAUDE_CODE);
    assert_eq!(reads(&mut lists), [OPENCODE, MODEL_RUNNER]);
    let fail = || Err("Routing isn't running right now.".into());
    assert!(lists.finish_read(OPENCODE, fail()));
    assert!(lists.finish_read(MODEL_RUNNER, fail()));
    assert!(!lists.due(), "a failure alone does not queue a retry");

    let mut chooser = chooser_on(CLAUDE_CODE, None, &mut lists);
    assert_eq!(reads(&mut lists), [OPENCODE]);
    assert_eq!(chooser.notice(), Some((READING_MODELS, false)));
    assert!(lists.finish_read(OPENCODE, fail()));
    chooser.list_changed(OPENCODE, &lists);
    assert!(!chooser.pick_tile(0, &mut lists));
    assert!(!lists.due());

    assert!(chooser.pick_tile(1, &mut lists));
    assert_eq!(reads(&mut lists), [MODEL_RUNNER]);
    assert!(lists.finish_read(MODEL_RUNNER, fail()));
    chooser.list_changed(MODEL_RUNNER, &lists);
    assert!(chooser.pick_tile(0, &mut lists));
    assert!(chooser.pick_tile(1, &mut lists));
    assert_eq!(
        chooser.notice(),
        Some(("Routing isn't running right now.", true))
    );
    let reopened = chooser_on(CLAUDE_CODE, None, &mut lists);
    assert_eq!(reopened.notice(), chooser.notice());
    assert_eq!(lists.start_reads().next(), None, "no more retries");
}

#[test]
fn choosing_picks_the_current_model_when_offered_and_sends_exactly_that() {
    let names = Names::new();
    let mut lists = lists_for(OPENCODE);
    assert!(lists.finish_read(
        CLAUDE_CODE,
        Ok(choices(&[
            ("anthropic", "claude-haiku-4-5"),
            ("anthropic", "claude-opus-5-5"),
            ("anthropic", "claude-sonnet-4-5"),
        ]))
    ));
    assert!(lists.finish_read(
        MODEL_RUNNER,
        Ok(choices(&[
            ("openai", "gpt-6-2-sol"),
            ("anthropic", "claude-opus-5-5")
        ]))
    ));
    let mut chooser = chooser_on(OPENCODE, Some(opus()), &mut lists);
    let rows: Vec<ModelRow> = chooser
        .rows(&names)
        .into_iter()
        .filter_map(Line::model)
        .collect();
    assert_eq!(rows[1].name, "Claude Opus 5.5");
    assert_eq!(rows[1].side, MODEL_NOW);
    assert!(rows[1].picked, "its model now is picked when offered");
    assert_eq!(rows[0].side, "Anthropic");
    assert_eq!(chooser.button().as_deref(), Some("Move to Claude Code"));
    assert_eq!(chooser.step_model(1), Some(Line::Model(2)));
    assert_eq!(chooser.step_model(1), None, "the last model stays picked");
    let (operation, request) = chooser.request("desk").unwrap();
    assert_eq!(operation.kind, "agent.switch_harness");
    assert_eq!(operation.target, "desk");
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(
        body["params"],
        json!({"agentId": "desk", "harness": "claude-code",
            "model": {"provider": "anthropic", "model": "claude-sonnet-4-5"}})
    );
    assert!(chooser.step_tile(1, &mut lists));
    assert!(
        !chooser.step_tile(1, &mut lists),
        "the last tile stays picked"
    );
    assert_eq!(chooser.model(), Some(&opus()));
    assert!(
        chooser
            .sentence("Clio", &names)
            .unwrap()
            .ends_with("It can\u{2019}t move off Model Runner yet.")
    );
    assert!(chooser.step_tile(-1, &mut lists));
    assert_eq!(chooser.tile().unwrap().harness, CLAUDE_CODE);
    assert_eq!(chooser.model(), Some(&opus()), "back to its model now");
}

#[test]
fn a_refusal_keeps_the_choice_and_both_buttons() {
    let names = Names::new();
    let mut lists = lists_for(OPENCODE);
    lists.finish_read(
        CLAUDE_CODE,
        Ok(choices(&[("anthropic", "claude-opus-5-5")])),
    );
    let mut chooser = chooser_on(OPENCODE, Some(opus()), &mut lists);
    chooser.start();
    assert!(!chooser.can_start(), "one press, one start");
    assert_eq!(
        chooser.finish(Err(StartFailure::Other(Failure::Refused(
            "agent_moving".into()
        )))),
        None
    );
    assert_eq!(
        chooser.note("Clio", &names).as_deref(),
        Some("Clio is moving to another computer. Try again once it\u{2019}s there.")
    );
    assert!(chooser.can_start(), "another press may try again");
    assert_eq!(
        chooser.finish(Ok(Started {
            switch_id: "s1".into()
        })),
        Some("s1".into())
    );
}

#[test]
fn a_failed_list_shows_routings_reason_and_keeps_one_read_before() {
    let mut lists = lists_for(CLAUDE_CODE);
    let mut chooser = chooser_on(CLAUDE_CODE, None, &mut lists);
    lists.finish_read(OPENCODE, Err("Routing isn't running right now.".into()));
    chooser.list_changed(OPENCODE, &lists);
    assert_eq!(chooser.tile().unwrap().harness, OPENCODE);
    assert_eq!(
        chooser.notice(),
        Some(("Routing isn't running right now.", true))
    );
    lists.finish_read(OPENCODE, Ok(choices(&[])));
    chooser.list_changed(OPENCODE, &lists);
    assert_eq!(
        chooser.empty_models(None).unwrap().open,
        Some(crate::panes::empty_models::Open::SignIns)
    );
    lists.finish_read(OPENCODE, Ok(choices(&[("openai", "gpt-6-2-sol")])));
    assert!(!lists.finish_read(OPENCODE, Err("later".into())));
    chooser.list_changed(OPENCODE, &lists);
    assert_eq!(chooser.notice(), None);
    assert!(chooser.model().is_some(), "with no model now, the first");
}

#[test]
fn empty_model_reasons_in_the_harness_change_use_the_picked_program() {
    for (choices, open) in crate::panes::empty_models::examples() {
        let mut lists = lists_for(CLAUDE_CODE);
        let mut chooser = chooser_on(CLAUDE_CODE, None, &mut lists);
        lists.finish_read(OPENCODE, Ok(choices));
        chooser.list_changed(OPENCODE, &lists);
        let here = chooser.empty_models(None).unwrap();
        // Withheld keys are withheld from every program alike.
        assert_eq!(here.words.contains("OpenCode 2"), here.withheld.is_empty());
        assert_eq!(here.open, open);
        assert_eq!(chooser.empty_models(Some("Birch")).unwrap().open, None);
    }
}

/// Once the person answered the request, routing may offer models. The list
/// is asked for again, and what it said stands until the answer comes.
#[test]
fn a_list_empty_over_withheld_keys_is_read_again_without_going_away() {
    use crate::wire::head_model::EmptyReason;
    let now = std::time::Instant::now();
    for (list, _) in crate::panes::empty_models::examples() {
        let withheld = matches!(list.empty_reason, Some(EmptyReason::KeysWithheld(_)));
        let mut lists = lists_for(CLAUDE_CODE);
        let mut chooser = chooser_on(CLAUDE_CODE, None, &mut lists);
        lists.finish_read(OPENCODE, Ok(list));
        chooser.list_changed(OPENCODE, &lists);
        lists.reread_withheld(now);
        assert_eq!(lists.pending_at(OPENCODE), withheld.then_some(now));
        if withheld {
            lists.retry_pending(OPENCODE, None);
            assert!(lists.due());
            assert!(!chooser.empty_models(None).unwrap().withheld.is_empty());
        }
    }
}

#[test]
fn steps_read_as_drawn() {
    use StepName::*;
    use StepState::*;
    let mut record = story(
        State::Running,
        &[
            (Hold, Done),
            (WrapUp, Running),
            (Translate, Pending),
            (Check, Pending),
            (MoveMemory, Pending),
            (FirstView, Pending),
            (Start, Pending),
        ],
    );
    record.steps[1].figures = Some(Figures {
        done: 340,
        total: 880,
    });
    let lines = step_lines(&record, "Clio", NOW, Zone::Utc);
    let words: Vec<_> = lines.iter().map(|line| line.words.as_str()).collect();
    assert_eq!(
        words,
        [
            "Pausing Clio",
            "Summarizing its history",
            "Preparing the new chat",
            "Checking its memory can move",
            "Moving its memory",
            "Setting up the new chat",
            "Starting on Claude Code",
        ]
    );
    assert_eq!(lines[0].mark, Mark::Done);
    assert_eq!(lines[1].mark, Mark::Running);
    assert_eq!(lines[1].note.as_deref(), Some("340 of 880"));
    assert_eq!(lines[1].bar.map(|f| f.done), Some(340));
    assert_eq!(lines[2].mark, Mark::NotStarted);
    // Waiting on its account until a time.
    record.steps[1].state = Waiting;
    record.steps[1].until_ms = Some(NOW + 60_000);
    let lines = step_lines(&record, "Clio", NOW, Zone::Utc);
    assert_eq!(lines[1].mark, Mark::Waiting);
    assert_eq!(lines[1].tone, Tone::Waiting);
    assert_eq!(
        lines[1].note.as_deref(),
        Some("Waits until 22:14 \u{b7} 340 of 880")
    );
    // And with no time.
    record.steps[1].until_ms = None;
    record.steps[3].state = Waiting;
    let lines = step_lines(&record, "Clio", NOW, Zone::Utc);
    assert_eq!(lines[1].note.as_deref(), Some("Waiting \u{b7} 340 of 880"));
    assert_eq!(lines[3].note.as_deref(), Some(WAITING));
    // The pause waits for a turn to end: its words say so.
    record.steps[0].state = Waiting;
    let lines = step_lines(&record, "Clio", NOW, Zone::Utc);
    assert_eq!(lines[0].words, "Waiting to pause the chat");
    assert_eq!(lines[0].mark, Mark::Running);
    assert_eq!(lines[0].note, None);
}

#[test]
fn chat_and_details_name_only_the_reported_reason_for_a_pause() {
    let mut reply = sample("status-hold-waiting.json")["replies"][0].clone();
    for (code, words) in [
        ("send_queued", "Waiting for message delivery"),
        ("tool_call_in_flight", "Waiting for a tool call"),
        (
            "session_moving",
            "Waiting for the transfer to another computer",
        ),
        ("compaction_wait", "Waiting for the history summary"),
        ("turn_in_flight", "Waiting for a change to the chat"),
        ("run_active", "Waiting for a run to finish"),
        ("command_pending", "Waiting for a command"),
        ("future_reason", "Waiting to pause the chat"),
    ] {
        reply["switch"]["steps"][0]["blocker"] =
            json!({"code":code,"text":"do not display raw service text"});
        let body = json!({"result":reply});
        let mut record = status_reply(Ok(body.to_string().into_bytes()))
            .unwrap()
            .unwrap();
        let line = chat_line(&record, "Example", NOW, Zone::Utc).unwrap();
        assert_eq!(
            line.words,
            format!("Moving to {}: {words}", harness_name(&record.to.harness))
        );
        assert_eq!(
            step_lines(&record, "Example", NOW, Zone::Utc)[0].words,
            words
        );
        record.steps[0].state = StepState::Running;
        assert_eq!(
            step_lines(&record, "Example", NOW, Zone::Utc)[0].words,
            "Pausing Example"
        );
    }
}

#[test]
fn pinned_steps_have_words_and_an_unknown_one_reads_one_more_step() {
    let import = step_lines(&record("status-import.json"), "Clio", NOW, Zone::Utc);
    assert_eq!(import[3].words, "Bringing its history into Model Runner");
    assert_eq!(import[3].mark, Mark::Running);
    assert_eq!(import[5].words, "Copying its undo history");
    assert_eq!(import[8].words, "Starting on Model Runner");
    let later = step_lines(&record("status-unknown-step.json"), "Clio", NOW, Zone::Utc);
    assert_eq!(later[7].words, "One more step");
    let waiting = step_lines(
        &record("status-wrap-up-waiting.json"),
        "Clio",
        NOW,
        Zone::Utc,
    );
    assert_eq!(
        waiting[1].note.as_deref(),
        Some("Waits until 22:14 \u{b7} 8 of 20")
    );
    assert_eq!(waiting[1].why, None);
}

/// A summary that no model may write waits until the person changes a setting.
/// The step says so in Magic Context's own sentence, which comes with the row
/// that Agent Coordination hands on.
#[test]
fn a_waiting_summary_says_what_it_waits_for() {
    let paused: Value = serde_json::from_str(fixture!(
        "mc-app-read-summarizer-cause-v2-pretag/paused.session-data.reply.json"
    ))
    .unwrap();
    let row = &paused["response"]["result"]["row"]["summarizer"];
    let step = |state: &str, row: &Value| {
        let step = json!({"name": "wrap_up", "state": state, "progress": row});
        let mut moving = record("status-wrap-up-waiting.json");
        moving.steps[1] = serde_json::from_value(step).unwrap();
        step_lines(&moving, "Clio", NOW, Zone::Utc).remove(1)
    };
    let sentence = row["cause"]["message"].as_str().unwrap();
    let line = step("waiting", row);
    assert_eq!(line.why.as_deref(), Some(sentence));
    assert!(line.spoken().ends_with(sentence));
    assert_eq!(step("running", row).why, None, "it goes on");
    let mut long = row.clone();
    long["cause"]["message"] = "a".repeat(301).into();
    assert_eq!(step("waiting", &long).why, None);
}

#[test]
fn a_switch_explains_a_waiting_or_paused_summary_only_during_the_wait() {
    let sample: Value = serde_json::from_str(fixture!(
        "harness-switch-app-v2/status-wrap-up-waiting.json"
    ))
    .unwrap();
    // Agent Coordination copies the summarizer row into progress, even
    // when the step has since ended. Exercise the full status reader with
    // the two services' recordings, not a separately constructed Step.
    for (inner, source) in [
        (
            "waiting",
            fixture!("mc-app-read-summarizer-cause-v3/waiting.session-data.reply.json"),
        ),
        (
            "paused",
            fixture!("mc-app-read-summarizer-cause-v3/paused.session-data.reply.json"),
        ),
        (
            "paused",
            fixture!(
                "mc-app-read-summarizer-cause-v3/spending-placement-changed.session-data.reply.json"
            ),
        ),
    ] {
        let session: Value = serde_json::from_str(source).unwrap();
        let summary = &session["response"]["result"]["row"]["summarizer"];
        assert_eq!(summary["state"], inner);
        let reason = summary["cause"]["message"].as_str().unwrap();
        assert!(!reason.is_empty());
        let now = session["response"]["result"]["as_of_ms"].as_i64().unwrap();
        for state in ["waiting", "running", "done", "failed", "pending"] {
            let mut body = json!({"result": sample["replies"][0]});
            let step = &mut body["result"]["switch"]["steps"][1];
            assert_eq!(step["name"], "wrap_up");
            step["state"] = json!(state);
            step["progress"] = summary.clone();
            step["untilMs"] = summary["until_ms"].clone();
            let record = status_reply(Ok(serde_json::to_vec(&body).unwrap()))
                .unwrap()
                .unwrap();
            let line = step_lines(&record, "Clio", now, Zone::Utc).remove(1);
            assert_eq!(
                line.why.as_deref(),
                (state == "waiting").then_some(reason),
                "{inner}/{state}"
            );
            assert_eq!(
                line.spoken().contains(reason),
                state == "waiting",
                "{inner}/{state}"
            );
        }
    }
}

#[test]
fn stop_shows_only_while_prefrontal_says_it_takes_effect() {
    let names = Names::new();
    let presses = Presses::default();
    let running = record("status-check.json");
    assert!(running.cancellable);
    let Shown::Moving { action, .. } = row(Some(&running), &presses, &names).shown() else {
        panic!("a running move shows its steps")
    };
    assert_eq!(action, Some(Action::Stop));
    let (operation, request) = stop("desk", &running).unwrap();
    assert_eq!(operation.kind, "agent.switch_harness_cancel");
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(body["params"], json!({"switchId": running.switch_id}));
    let memory = record("status-move-memory.json");
    let Shown::Moving { action, .. } = row(Some(&memory), &presses, &names).shown() else {
        panic!("a running move shows its steps")
    };
    assert_eq!(action, None, "past the point of no return");
    assert!(stop("desk", &memory).is_none());
}

#[test]
fn too_late_to_stop_reads_once_more_and_says_so() {
    let names = Names::new();
    let mut presses = Presses {
        sending: true,
        ..Presses::default()
    };
    let refused = Err(Failure::Refused("switch_not_cancellable".into()));
    assert!(stopped(&mut presses, &refused), "read the move again");
    assert!(!presses.sending);
    let running = record("status-check.json");
    let Shown::Moving { action, .. } = row(Some(&running), &presses, &names).shown() else {
        panic!("a running move shows its steps")
    };
    assert_eq!(action, Some(Action::NotStoppable));
    let mut other = Presses::default();
    assert!(!stopped(&mut other, &Err(Failure::Unanswered)));
    let Shown::Moving { note, action, .. } = row(Some(&running), &other, &names).shown() else {
        panic!("a running move shows its steps")
    };
    assert_eq!(note.as_deref(), Some(super::super::UNANSWERED));
    assert_eq!(action, Some(Action::Stop), "the stop may be pressed again");
}

/// A stop the app never sent says so. One pressed after a stop that may have
/// arrived says nothing sure of that one, and neither does a try again.
#[test]
fn an_unsent_stop_or_try_says_so_unless_an_earlier_one_may_have_arrived() {
    let names = Names::new();
    let running = record("status-check.json");
    let note = |presses: &Presses| match row(Some(&running), presses, &names).shown() {
        Shown::Moving { note, .. } => note.unwrap(),
        _ => panic!("a running move shows its steps"),
    };
    for (first, words) in [
        (Failure::Unsent, super::super::NOT_SENT),
        (Failure::Unanswered, super::super::UNANSWERED),
    ] {
        let mut stop = Presses::default();
        let mut retry = Presses::default();
        for failure in [first, Failure::Unsent] {
            stop.send();
            assert!(!stopped(&mut stop, &Err(failure.clone())));
            assert_eq!(note(&stop), words);
            retry.send();
            retry.retried(Err(StartFailure::Other(failure)));
            assert_eq!(note(&retry), words);
        }
    }
}

#[test]
fn a_stuck_move_says_so_and_tries_the_same_harness_and_model_again() {
    let names = Names::new();
    let presses = Presses::default();
    let stuck = record("status-stuck-source-advanced.json");
    let Shown::Moving {
        title,
        alert,
        steps,
        action,
        ..
    } = row(Some(&stuck), &presses, &names).shown()
    else {
        panic!("a stuck move shows its steps")
    };
    assert_eq!(title, "Moving to Claude Code");
    assert_eq!(
        alert.as_deref(),
        Some("The move didn\u{2019}t finish. Clio is paused until it does.")
    );
    assert_eq!(steps[6].mark, Mark::Failed);
    assert_eq!(steps[6].note.as_deref(), Some(DIDNT_FINISH));
    assert_eq!(action, Some(Action::TryAgain));
    let (operation, request) = retry("desk", &stuck).unwrap();
    assert_eq!(operation.kind, "agent.switch_harness");
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(
        body["params"],
        json!({"agentId": "desk", "harness": "claude-code",
            "model": {"provider": "anthropic", "model": "claude"}})
    );
    assert!(retry("desk", &record("status-check.json")).is_none());
    let mut refused = Presses::default();
    refused.retried(Err(StartFailure::Other(Failure::Refused(
        "store_unavailable".into(),
    ))));
    let Shown::Moving { note, .. } = row(Some(&stuck), &refused, &names).shown() else {
        panic!("a stuck move shows its steps")
    };
    assert_eq!(
        note.as_deref(),
        Some("The computer couldn\u{2019}t start the move just now. Try again in a moment.")
    );
}

#[test]
fn how_a_move_ended_reads() {
    let names = Names::new();
    let presses = Presses::default();
    let mut done = record("status-done.json");
    done.to.model = Some(opus());
    assert_eq!(
        row(Some(&done), &presses, &names).shown(),
        Shown::Done {
            title: "Model Runner \u{b7} Claude Opus 5.5".into(),
            banner: "Clio now runs on Model Runner.".into(),
        }
    );
    let cancelled = record("status-aborted-cancelled.json");
    assert_eq!(
        row(Some(&cancelled), &presses, &names).shown(),
        Shown::Stopped {
            title: "OpenCode 2 \u{b7} Claude".into(),
            first: "The move stopped. Clio carries on as before.".into(),
            second: Some("You stopped the move.".into()),
        }
    );
    let at_rest = row(None, &presses, &names).shown();
    assert_eq!(
        at_rest,
        Shown::Rest {
            harness: "OpenCode 2".into(),
            model: None
        }
    );
}

/// A move whose check stalled reads as aborted, with the sheet's two
/// lines for the stop: the first says Clio carries on as before, and the
/// second names the step it stopped in and that the step made no progress
/// for an hour. A stalled summary reads the same way; a check that failed
/// outright says nothing of an hour.
#[test]
fn an_aborted_move_whose_step_stalled_says_how_long_it_waited() {
    let names = Names::new();
    let presses = Presses::default();
    let stalled = record("status-aborted-check-stalled.json");
    assert_eq!(stalled.state, State::Aborted);
    assert!(!stalled.state.open());
    assert_eq!(stalled.failed().unwrap().name, StepName::Check);
    assert_eq!(
        row(Some(&stalled), &presses, &names).shown(),
        Shown::Stopped {
            title: "OpenCode 2 \u{b7} Claude".into(),
            first: "The move stopped. Clio carries on as before.".into(),
            second: Some(
                "It stopped while checking its memory can move. That made no progress for an hour. Try again later."
                    .into()
            ),
        }
    );
    let summary = record("status-aborted-wrap-up-stalled.json");
    assert_eq!(
        stopped_line(&summary, "Clio").as_deref(),
        Some(
            "It stopped while summarizing its history. That made no progress for an hour. Try again later."
        )
    );
    let failed = record("status-aborted-check-failed.json");
    assert!(!failed.stopped.as_ref().unwrap().stalled());
    assert_eq!(
        stopped_line(&failed, "Clio").as_deref(),
        Some("It stopped while checking its memory can move.")
    );
}

#[test]
fn a_summary_spending_limit_replaces_the_generic_stop_without_claiming_a_stall() {
    let recorded: Value = serde_json::from_str(fixture!(
        "harness-switch-app-v2/status-aborted-spend-limit.json"
    ))
    .unwrap();
    let mut reply = recorded["replies"][0].clone();
    let message = "This chat needs a summary before it can move, but a spending limit is \
                   reached. Nothing moved; raise the limit, or try again when it starts anew.";
    let status = |reply: &Value| {
        let body = json!({"result": reply});
        let record = status_reply(Ok(body.to_string().into_bytes()))
            .unwrap()
            .unwrap();
        let Shown::Stopped { first, second, .. } =
            row(Some(&record), &Presses::default(), &Names::new()).shown()
        else {
            panic!("expected a stopped move");
        };
        (first, second)
    };
    assert_eq!(status(&reply), (message.into(), None));
    reply["switch"]["stopped"]["detail"]["reason"] = json!("other");
    let (first, second) = status(&reply);
    assert_eq!(first, "The move stopped. Clio carries on as before.");
    assert_eq!(
        second.as_deref(),
        Some("It stopped while summarizing its history.")
    );
}

#[test]
fn a_stopped_move_names_the_step_it_stopped_in() {
    let check = record("status-aborted-check-failed.json");
    assert_eq!(
        stopped_line(&check, "Clio").as_deref(),
        Some("It stopped while checking its memory can move.")
    );
    let mut hold = check.clone();
    for step in &mut hold.steps {
        step.state = StepState::Pending;
    }
    hold.steps[0].state = StepState::Failed;
    assert_eq!(
        stopped_line(&hold, "Clio").as_deref(),
        Some("It stopped while pausing Clio.")
    );
    let mut wrap = hold.clone();
    wrap.steps[0].state = StepState::Done;
    wrap.steps[1].state = StepState::Failed;
    assert_eq!(
        stopped_line(&wrap, "Clio").as_deref(),
        Some("It stopped while summarizing its history.")
    );
    // The step that copies the old chat's undo history has words of its own.
    let mut code = hold.clone();
    code.steps[0].name = StepName::CodeHistory;
    assert_eq!(
        stopped_line(&code, "Clio").as_deref(),
        Some("It stopped while copying its undo history.")
    );
    let mut unknown = hold.clone();
    unknown.steps[0].name = StepName::Other("future_step".into());
    assert_eq!(stopped_line(&unknown, "Clio"), None);
    let mut none = hold;
    none.steps[0].state = StepState::Done;
    assert_eq!(stopped_line(&none, "Clio"), None);
    let mut cancelled = none;
    cancelled.stopped = Some(Stopped {
        code: "cancelled".into(),
        message: None,
        detail: None,
    });
    assert_eq!(
        stopped_line(&cancelled, "Clio").as_deref(),
        Some("You stopped the move.")
    );
}

#[test]
fn the_chat_shows_one_line_while_the_move_runs_waits_or_is_stuck() {
    use StepName::*;
    use StepState::*;
    let line = |record: &Switch| chat_line(record, "Clio", NOW, Zone::Utc);
    let mut record = story(
        State::Running,
        &[(Hold, Done), (WrapUp, Running), (Translate, Pending)],
    );
    record.steps[1].figures = Some(Figures {
        done: 340,
        total: 880,
    });
    assert_eq!(
        line(&record),
        Some(ChatLine {
            words: "Moving to Claude Code: Summarizing its history \u{b7} 340 of 880".into(),
            tone: Tone::Quiet,
        })
    );
    record.steps[1].state = Waiting;
    record.steps[1].until_ms = Some(NOW + 60_000);
    assert_eq!(
        line(&record),
        Some(ChatLine {
            words: "Moving to Claude Code: Summarizing its history waits until 22:14".into(),
            tone: Tone::Waiting,
        })
    );
    let turn = story(State::Running, &[(Hold, Waiting), (WrapUp, Pending)]);
    assert_eq!(
        line(&turn).unwrap().words,
        "Moving to Claude Code: Waiting to pause the chat"
    );
    let memory = story(
        State::Running,
        &[(Check, Done), (MoveMemory, Running), (Start, Pending)],
    );
    assert_eq!(
        line(&memory).unwrap().words,
        "Moving to Claude Code: Moving its memory"
    );
    let stuck = story(State::Stuck, &[(MoveMemory, Done), (FirstView, Failed)]);
    assert_eq!(
        line(&stuck),
        Some(ChatLine {
            words: "The move to Claude Code didn\u{2019}t finish. Clio is paused until it does."
                .into(),
            tone: Tone::Failed,
        })
    );
    assert_eq!(line(&story(State::Done, &[(Start, Done)])), None);
    assert_eq!(line(&story(State::Aborted, &[(Hold, Failed)])), None);
}

#[test]
fn the_rail_reads_the_fleet_row_alone() {
    let row = sample("fleet-status.json")["replies"][0]["agents"][0].clone();
    let row: crate::wire::residence::Residence = serde_json::from_value(row).unwrap();
    let mut summary = row.switch.unwrap();
    assert_eq!(
        rail_line(Some(&summary)).as_deref(),
        Some("Moving to Claude Code")
    );
    summary.state = State::Stuck;
    assert_eq!(
        rail_line(Some(&summary)).as_deref(),
        Some("Moving to Claude Code"),
        "stuck is still open"
    );
    summary.state = State::Done;
    assert_eq!(rail_line(Some(&summary)), None);
    assert_eq!(rail_line(None), None);
}

#[test]
fn the_move_is_followed_for_the_open_details_and_chats_with_a_move() {
    let open = |agent: &str| agent == "b";
    let set = followed(Some("a"), ["b", "c"], open);
    assert_eq!(set.into_iter().collect::<Vec<_>>(), ["a", "b"]);
    assert!(followed(None, ["c"], open).is_empty());
}

#[test]
fn a_followed_record_drives_the_row_until_it_ends() {
    let names = Names::new();
    let presses = Presses::default();
    let mut followed = Followed::default();
    followed.apply(Some(record("status-check.json")), 1_700_000_060_000);
    let shown = row(followed.record.as_ref(), &presses, &names).shown();
    assert!(matches!(shown, Shown::Moving { .. }));
}

/// Routing's list with each model's billing as routing marks it.
fn billed(models: &[(&str, &str, &str)]) -> Choices {
    let models: Vec<Value> = models
        .iter()
        .map(|(provider, model, billing)| {
            json!({"provider": provider, "model": model, "service_tiers": ["standard"],
                "billing": billing, "pin_only": *billing == "per_token"})
        })
        .collect();
    serde_json::from_value(
        json!({"catalog_version": "41", "runner_module": "broca", "models": models}),
    )
    .unwrap()
}

#[test]
fn models_paid_per_use_fold_under_a_closed_heading_that_the_keys_open() {
    let names = Names::new();
    let mut lists = lists_for(OPENCODE);
    assert!(lists.finish_read(
        MODEL_RUNNER,
        Ok(billed(&[
            (
                "fireworks",
                "accounts/fireworks/models/deepseek-v3",
                "per_token"
            ),
            ("openai", "gpt-6-2-sol", "subscription"),
            ("openrouter", "qwen/qwen3-coder", "per_token"),
        ]))
    ));
    let mut chooser = chooser_on(OPENCODE, None, &mut lists);
    chooser.step_tile(1, &mut lists);
    let shown = |chooser: &Chooser| -> Vec<String> {
        chooser
            .rows(&names)
            .into_iter()
            .map(|line| match line {
                Line::Model(row) => row.name,
                Line::Heading(heading) => heading.spoken(),
            })
            .collect()
    };
    assert_eq!(
        shown(&chooser),
        ["GPT-6.2 Sol", "Paid per use, 2 models, closed"],
        "the plan's model first, the paid ones folded"
    );
    assert_eq!(
        chooser.model().map(|model| model.model.as_str()),
        Some("gpt-6-2-sol"),
        "the first model shown starts picked, not the first routing lists"
    );
    assert!(matches!(chooser.step_model(1), Some(Line::Heading(_))));
    assert!(chooser.on_heading());
    assert_eq!(chooser.step_model(1), None, "nothing shows under it");
    assert!(chooser.open_paid(true));
    assert_eq!(
        shown(&chooser),
        [
            "GPT-6.2 Sol",
            "Paid per use, 2 models, open",
            "Deepseek V3",
            "Qwen3 Coder"
        ]
    );
    assert_eq!(chooser.step_model(1), Some(Line::Model(0)));
    assert!(!chooser.on_heading());
    assert_eq!(
        chooser.model().map(|model| model.provider.as_str()),
        Some("fireworks")
    );
    // Back on the heading, Return closes it again over the paid pick.
    assert!(matches!(chooser.step_model(-1), Some(Line::Heading(_))));
    chooser.press_heading();
    assert_eq!(shown(&chooser).len(), 2);

    // An Alfonso whose model now is paid per use finds the list open on it.
    let now = ModelRef {
        provider: "openrouter".into(),
        model: "qwen/qwen3-coder".into(),
    };
    lists.finish_read(
        MODEL_RUNNER,
        Ok(billed(&[
            ("openai", "gpt-6-2-sol", "subscription"),
            ("openrouter", "qwen/qwen3-coder", "per_token"),
        ])),
    );
    let mut chooser = chooser_on(OPENCODE, Some(now.clone()), &mut lists);
    chooser.step_tile(1, &mut lists);
    assert_eq!(chooser.model(), Some(&now));
    assert_eq!(
        shown(&chooser),
        ["GPT-6.2 Sol", "Paid per use, 1 model, open", "Qwen3 Coder"]
    );
}

#[test]
fn a_list_of_models_all_paid_per_use_has_no_heading() {
    let names = Names::new();
    let mut lists = lists_for(OPENCODE);
    lists.finish_read(
        MODEL_RUNNER,
        Ok(billed(&[
            (
                "fireworks",
                "accounts/fireworks/models/deepseek-v3",
                "per_token",
            ),
            ("openrouter", "qwen/qwen3-coder", "per_token"),
        ])),
    );
    let mut chooser = chooser_on(OPENCODE, None, &mut lists);
    chooser.step_tile(1, &mut lists);
    let rows = chooser.rows(&names);
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|line| matches!(line, Line::Model(_))));
}

/// Routing's reply in its live shape, wrapped in `result`: two providers
/// share the model id `gpt-6-luna` and so its name, one billed by its plan
/// and one by the token; `anthropic-platform` bills its one model by the
/// token; one model carries no billing mark and one a mark this app doesn't
/// know.
fn billing_choices() -> Choices {
    let body = json!({"result": {
        "catalog_version": "41",
        "runner_module": "thalamus-harness",
        "models": [
            {"provider": "openai-platform", "model": "gpt-6-luna", "service_tiers": ["standard"],
                "billing": "per_token"},
            {"provider": "openai", "model": "gpt-6-luna", "service_tiers": ["standard"],
                "billing": "subscription"},
            {"provider": "anthropic-platform", "model": "claude-opus-5-5",
                "service_tiers": ["standard"], "billing": "per_token"},
            {"provider": "openai", "model": "gpt-6-2-sol", "service_tiers": ["standard"]},
            {"provider": "zai", "model": "glm-5", "service_tiers": ["standard"],
                "billing": "a-billing-from-later"}
        ]
    }});
    crate::wire::head_model::choices(&serde_json::to_vec(&body).unwrap()).unwrap()
}

fn label_of(name: &str, detail: Option<&str>) -> Label {
    Label {
        name: name.into(),
        detail: detail.map(str::to_owned),
    }
}

#[test]
fn a_shared_name_shows_its_provider_and_every_model_billed_by_the_token_says_so() {
    let names = Names::new();
    let models = offered(billing_choices());
    let shown: Vec<(&str, &str)> = models
        .iter()
        .map(|one| (one.model.provider.as_str(), one.model.model.as_str()))
        .collect();
    assert_eq!(
        shown,
        [
            ("anthropic-platform", "claude-opus-5-5"),
            ("openai", "gpt-6-2-sol"),
            ("openai", "gpt-6-luna"),
            ("openai-platform", "gpt-6-luna"),
            ("zai", "glm-5"),
        ]
    );
    let expected = [
        label_of("Claude Opus 5.5", Some("Pay per token")),
        label_of("GPT-6.2 Sol", None),
        label_of("GPT-6 Luna", Some("OpenAI")),
        label_of("GPT-6 Luna", Some("OpenAI Platform \u{b7} Pay per token")),
        label_of("Glm 5", None),
    ];
    assert_eq!(
        labels(&models, &names),
        expected,
        "a provider only where names collide; billing only where routing says per token; \
         a plan's model and an unmarked one carry no billing words"
    );
    for (at, label) in expected.iter().enumerate() {
        assert_eq!(
            super::label(&models, at, &names).as_ref(),
            Some(label),
            "one model's label matches the whole list's, at {at}"
        );
    }
    assert_eq!(super::label(&models, models.len(), &names), None);
    assert_eq!(
        expected[3].in_sentence(),
        "GPT-6 Luna (OpenAI Platform \u{b7} Pay per token)"
    );
    assert_eq!(expected[1].in_sentence(), "GPT-6.2 Sol");
    assert_eq!(
        expected[3].spoken(),
        "GPT-6 Luna, OpenAI Platform, Pay per token"
    );
    assert_eq!(expected[4].spoken(), "Glm 5");
    assert!(models[3].paid() && !models[2].paid() && !models[1].paid());
    assert_eq!(models[1].billing, Billing::Unknown, "no mark is not a plan");
    assert_eq!(models[4].billing, Billing::Unknown);
}

#[test]
fn the_move_list_keeps_its_providers_adds_billing_and_the_sentence_names_the_pick_the_same_way() {
    let names = Names::new();
    let mut lists = lists_for(OPENCODE);
    assert!(lists.finish_read(CLAUDE_CODE, Ok(billing_choices())));
    let luna = ModelRef {
        provider: "openai".into(),
        model: "gpt-6-luna".into(),
    };
    let mut chooser = chooser_on(OPENCODE, Some(luna), &mut lists);
    let sides = |chooser: &Chooser| -> Vec<(usize, String, String)> {
        chooser
            .rows(&names)
            .into_iter()
            .filter_map(Line::model)
            .map(|row| (row.at, row.name, row.side))
            .collect()
    };
    let collapsed = sides(&chooser);
    assert_eq!(
        collapsed,
        [
            (1, "GPT-6.2 Sol".into(), "OpenAI".into()),
            (2, "GPT-6 Luna".into(), "its model now \u{b7} OpenAI".into()),
            (4, "Glm 5".into(), "Zai".into()),
        ],
        "the paid models fold away, and the model it runs now still names \
         the provider it shares a name with"
    );
    assert!(chooser.open_paid(true));
    let expanded = sides(&chooser);
    assert_eq!(
        expanded[3..],
        [
            (
                0,
                "Claude Opus 5.5".into(),
                "Anthropic Platform \u{b7} Pay per token".into()
            ),
            (
                3,
                "GPT-6 Luna".into(),
                "OpenAI Platform \u{b7} Pay per token".into()
            ),
        ]
    );
    assert_eq!(expanded[..3], collapsed[..], "opening changes no label");

    // The paid GPT-6 Luna is picked by its place, so the move names its own
    // provider, never the plan's model of the same name.
    assert!(chooser.pick_model(3));
    let label = chooser.label(&names).unwrap();
    assert_eq!(
        label.detail.as_deref(),
        Some("OpenAI Platform \u{b7} Pay per token")
    );
    assert!(
        chooser
            .sentence("Clio", &names)
            .unwrap()
            .contains("on Claude Code with GPT-6 Luna (OpenAI Platform \u{b7} Pay per token). ")
    );
    let (_, request) = chooser.request("desk").unwrap();
    let body: Value = serde_json::from_slice(&request.body()).unwrap();
    assert_eq!(
        body["params"]["model"],
        json!({"provider": "openai-platform", "model": "gpt-6-luna"})
    );

    // A model with nothing to tell it apart is named plainly.
    assert!(chooser.pick_model(4));
    assert!(
        chooser
            .sentence("Clio", &names)
            .unwrap()
            .contains("with Glm 5. ")
    );
    let row = chooser
        .rows(&names)
        .into_iter()
        .filter_map(Line::model)
        .find(|row| row.at == 3)
        .unwrap();
    assert_eq!(row.spoken(), "GPT-6 Luna, OpenAI Platform, Pay per token");
}

/// The open choice asks the catalog for exactly the ids its names are
/// looked up by: every model of the picked list in routing's order, the one
/// folded away under the paid heading too, each made by the same rule for
/// whatever provider it names, then the model a refused start names once
/// the list no longer holds it.
#[test]
fn the_choice_asks_for_the_ids_its_names_are_looked_up_by() {
    let listed = [
        ("google", "antigravity-gemini-4-neon", "per_token"),
        ("openrouter", "openrouter/auto", "subscription"),
        ("", "bare-model", "subscription"),
        ("anthropic", "claude-opus-5-5", "subscription"),
    ];
    let ids = [
        "google/antigravity-gemini-4-neon",
        "openrouter/auto",
        "bare-model",
        "anthropic/claude-opus-5-5",
    ];
    let mut lists = lists_for(OPENCODE);
    assert!(lists.finish_read(CLAUDE_CODE, Ok(billed(&listed))));
    let mut chooser = chooser_on(OPENCODE, Some(opus()), &mut lists);
    assert_eq!(chooser.catalog_ids(), ids);
    for (one, id) in offered(billed(&listed)).iter().zip(ids) {
        let names = Names::from([(
            id.to_owned(),
            Some(crate::wire::model_names::ModelName {
                name: "Named".into(),
                provider: None,
                variant: None,
            }),
        )]);
        assert_eq!(model_words(&one.model, &names), "Named", "{id}");
    }

    chooser.start();
    chooser.finish(Err(StartFailure::Other(Failure::Refused(
        "model_not_served".into(),
    ))));
    assert_eq!(chooser.catalog_ids(), ids, "the refused pick is listed");
    assert!(lists.finish_read(
        CLAUDE_CODE,
        Ok(billed(&[(
            "google",
            "antigravity-gemini-4-carbon",
            "subscription"
        )])),
    ));
    chooser.list_changed(CLAUDE_CODE, &lists);
    assert_eq!(
        chooser.catalog_ids(),
        [
            "google/antigravity-gemini-4-carbon",
            "anthropic/claude-opus-5-5"
        ],
        "the refusal still names the model routing no longer lists"
    );
}

/* ------------------------------------------------ Prefrontal's targets */

/// Prefrontal's pinned list of move targets `name`, read as the app reads
/// its live reply.
fn served(name: &str) -> Targets {
    let path = format!(
        "{}/../../fixtures/harness-switch-targets-v1/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let live = json!({"result": sample["replies"][0]});
    Targets::Served(wire::targets_reply(Ok(live.to_string().into_bytes())).unwrap())
}

/// Each tile as "name: the line under it", and whether it can be picked.
fn drawn(tiles: &[Tile]) -> Vec<(String, bool)> {
    tiles
        .iter()
        .map(|tile| {
            (
                format!("{}: {}", tile.title, tile.under().unwrap_or("-")),
                tile.offered(),
            )
        })
        .collect()
}

/// Claude Code and Model Runner are offered; Antigravity is drawn in
/// Prefrontal's order, dimmed, until Third-Party Harnesses declares the
/// move, and then offered too.
#[test]
fn a_fonso_on_opencode_is_offered_claude_code_model_runner_and_antigravity_once_declared() {
    let targets = served("targets-thalamus-opencode2.json");
    let tiles = targets.tiles(OPENCODE, "Clio");
    assert_eq!(
        drawn(&tiles),
        [
            ("Claude Code: Anthropic models".into(), true),
            (format!("Antigravity: {NOT_SUPPORTED}"), false),
            ("Model Runner: Every model".into(), true),
        ]
    );
    assert_eq!(
        tiles
            .iter()
            .map(|tile| tile.runner.as_str())
            .collect::<Vec<_>>(),
        ["thalamus-harness", "thalamus-harness", "broca"]
    );
    assert!(targets.shows(OPENCODE));
    assert!(targets.movable(OPENCODE));
    assert_eq!(targets.blocked(OPENCODE, "Clio"), None);

    let declared = served("targets-antigravity-offered.json");
    let tiles = declared.tiles(OPENCODE, "Clio");
    assert_eq!(
        drawn(&tiles),
        [
            ("Claude Code: Anthropic models".into(), true),
            ("Antigravity: Gemini and Claude models".into(), true),
            ("Model Runner: Every model".into(), true),
        ]
    );
    assert_eq!(tiles[1].harness, ANTIGRAVITY);
    assert_eq!(tiles[1].runner, "thalamus-harness");
    assert!(declared.movable(OPENCODE));
    assert_eq!(declared.blocked(OPENCODE, "Clio"), None);
}

/// Model Runner refuses `same_harness` and is never drawn; the other three
/// can't be moved to from there, so Move is disabled with that reason.
#[test]
fn a_fonso_on_model_runner_sees_why_it_cant_move() {
    let targets = served("targets-model-runner.json");
    assert_eq!(
        drawn(&targets.tiles(MODEL_RUNNER, "Clio")),
        [
            (format!("OpenCode 2: {NOT_SUPPORTED}"), false),
            (format!("Claude Code: {NOT_SUPPORTED}"), false),
            (format!("Antigravity: {NOT_SUPPORTED}"), false),
        ]
    );
    assert!(targets.shows(MODEL_RUNNER), "the row shows for it now");
    assert!(!targets.movable(MODEL_RUNNER));
    assert_eq!(
        targets.blocked(MODEL_RUNNER, "Clio").as_deref(),
        Some("Moving to another harness isn\u{2019}t supported yet."),
        "the row names the whole move; each tile keeps its own words"
    );
}

/// A Fonso moving to another computer: every harness, its own included,
/// is refused with a code the app words as not available now.
#[test]
fn a_moving_fonso_is_offered_nowhere() {
    let targets = served("targets-agent-moving.json");
    let tiles = targets.tiles(OPENCODE, "Clio");
    assert_eq!(
        drawn(&tiles),
        [
            (format!("OpenCode 2: {NOT_NOW}"), false),
            (format!("Claude Code: {NOT_NOW}"), false),
            (format!("Antigravity: {NOT_NOW}"), false),
            (format!("Model Runner: {NOT_NOW}"), false),
        ],
        "only same_harness is left out"
    );
    assert!(targets.shows(OPENCODE));
    assert!(!targets.movable(OPENCODE));
    assert_eq!(
        targets.blocked(OPENCODE, "Clio").as_deref(),
        Some("Moving to another harness isn\u{2019}t available right now.")
    );
    let mut lists = DestinationLists::default();
    lists.want(&tiles);
    assert!(
        !lists.due(),
        "no list is read for a harness that can't be picked"
    );
    let chooser = Chooser::new(tiles, Some(opus()), &mut lists);
    assert_eq!(chooser.tile(), None);
    assert_eq!(chooser.button(), None);
    assert!(chooser.request("desk").is_none());
}

/// When every harness is refused, the row's line comes from the first
/// refused one, worded for the whole move, with what is missing named as
/// the tile names it.
#[test]
fn the_rows_line_names_the_whole_move_from_the_first_refusal() {
    let target = |harness: &str, reason: &str, missing: &[&str]| Target {
        harness: harness.into(),
        runner_module: "thalamus-harness".into(),
        title: harness_name(harness),
        offered: false,
        reason: Some(reason.into()),
        missing: missing.iter().map(|id| (*id).to_owned()).collect(),
        history: None,
        notice: None,
    };
    let unavailable = Targets::Served(vec![
        target(OPENCODE, "same_harness", &[]),
        target(
            CLAUDE_CODE,
            "move_unavailable",
            &["thalamus-harness", "aft"],
        ),
        target(MODEL_RUNNER, "harness_unsupported", &[]),
    ]);
    assert_eq!(
        unavailable.blocked(OPENCODE, "Clio").as_deref(),
        Some(
            "Moving to another harness isn\u{2019}t available right now. Third-Party \
             Harnesses and Agent Foundational Toolkit aren\u{2019}t ready for it."
        )
    );
    let unnamed = Targets::Served(vec![target(CLAUDE_CODE, "move_unavailable", &[])]);
    assert_eq!(
        unnamed.blocked(OPENCODE, "Clio").as_deref(),
        Some(MOVE_NOT_NOW)
    );
    let later = Targets::Served(vec![target(CLAUDE_CODE, "a_code_from_later", &[])]);
    assert_eq!(
        later.blocked(OPENCODE, "Clio").as_deref(),
        Some(MOVE_NOT_NOW)
    );
    let supported = Targets::Served(vec![target(CLAUDE_CODE, "harness_unsupported", &[])]);
    assert_eq!(
        supported.blocked(OPENCODE, "Clio").as_deref(),
        Some(MOVE_NOT_SUPPORTED)
    );
}

/// Model Runner isn't ready on this computer: dimmed, naming what it
/// lacks by the app's own name for it; Antigravity is dimmed as not
/// supported; Claude Code is picked.
#[test]
fn move_unavailable_names_what_is_missing_and_dims_the_tile() {
    let targets = served("targets-move-unavailable.json");
    let tiles = targets.tiles(OPENCODE, "Clio");
    assert_eq!(
        drawn(&tiles),
        [
            ("Claude Code: Anthropic models".into(), true),
            (format!("Antigravity: {NOT_SUPPORTED}"), false),
            (
                format!("Model Runner: {NOT_HERE} Model Runner isn\u{2019}t ready for it."),
                false
            ),
        ]
    );
    let mut lists = DestinationLists::default();
    lists.want(&tiles);
    assert_eq!(reads(&mut lists), [CLAUDE_CODE]);
    let mut chooser = Chooser::new(tiles, Some(opus()), &mut lists);
    assert_eq!(chooser.tile_at(), Some(0));
    for dimmed in [1, 2] {
        assert!(
            !chooser.pick_tile(dimmed, &mut lists),
            "a dimmed tile can't be picked: {dimmed}"
        );
    }
    assert!(
        !chooser.step_tile(1, &mut lists),
        "\u{2192} passes over both and stops at the end"
    );
    assert_eq!(chooser.tile().unwrap().harness, CLAUDE_CODE);
}

#[test]
fn refusal_words_follow_the_code_and_name_only_known_modules() {
    let target = |reason: &str, missing: &[&str]| Target {
        harness: "pi".into(),
        runner_module: "pi-runner".into(),
        title: "Pi".into(),
        offered: false,
        reason: Some(reason.into()),
        missing: missing.iter().map(|id| (*id).to_owned()).collect(),
        history: None,
        notice: None,
    };
    assert_eq!(
        target_refusal(&target("harness_unsupported", &[]), "Clio").as_deref(),
        Some(NOT_SUPPORTED)
    );
    assert_eq!(
        target_refusal(&target("move_unavailable", &[]), "Clio").as_deref(),
        Some(NOT_HERE)
    );
    assert_eq!(
        target_refusal(&target("move_unavailable", &["some-new-module"]), "Clio").as_deref(),
        Some(NOT_HERE),
        "an id the app can't name is left out"
    );
    assert_eq!(
        target_refusal(
            &target(
                "move_unavailable",
                &[
                    "thalamus-harness",
                    "magic-context",
                    "thalamus-harness",
                    "opencode2"
                ]
            ),
            "Clio"
        )
        .as_deref(),
        Some(
            "Not available on this computer right now. Third-Party Harnesses, Context and \
             Memory Manager and OpenCode 2 aren\u{2019}t ready for it."
        )
    );
    assert_eq!(
        target_refusal(&target("agent_archived", &[]), "Clio").as_deref(),
        Some(NOT_NOW)
    );
    assert_eq!(
        target_refusal(&target("a_code_from_later", &[]), "Clio").as_deref(),
        Some(NOT_NOW)
    );
    let mut offered = target("ignored", &[]);
    offered.offered = true;
    offered.harness = "a-harness-from-later".into();
    assert_eq!(target_refusal(&offered, "Clio"), None);
    // A harness this app doesn't know has no line under its name.
    let unknown = Targets::Served(vec![offered]);
    assert_eq!(unknown.tiles(OPENCODE, "Clio")[0].under(), None);
}

/// An older Prefrontal keeps the fixed tiles and the app's own rule; a
/// read that failed or is on its way shows no tile at all, while the row
/// follows the app's own rule.
#[test]
fn an_older_prefrontal_or_a_failed_read_keeps_todays_rule() {
    let older = Targets::Older;
    assert_eq!(older.tiles(OPENCODE, "Clio"), fixed_tiles(OPENCODE));
    assert!(older.shows(CLAUDE_CODE) && older.movable(CLAUDE_CODE));
    assert!(!older.shows(MODEL_RUNNER) && !older.movable(MODEL_RUNNER));
    for open in [Targets::Reading, Targets::Failed] {
        assert!(open.tiles(OPENCODE, "Clio").is_empty(), "{open:?}");
        assert!(open.shows(OPENCODE), "{open:?}");
        assert!(!open.shows(MODEL_RUNNER), "{open:?}");
        assert_eq!(open.blocked(OPENCODE, "Clio"), None, "{open:?}");
    }
    assert_eq!(Targets::Reading.notice(), Some((READING_TARGETS, false)));
    assert_eq!(Targets::Failed.notice(), Some((TARGETS_FAILED, true)));
    assert_eq!(older.notice(), None);
}

#[test]
fn the_list_is_read_once_and_again_only_after_a_failure() {
    let mut read = TargetsRead::default();
    assert!(read.due());
    assert!(read.start());
    assert!(!read.start(), "one read");
    assert!(!read.read_again(), "nothing to read again while reading");
    assert!(read.finish(Err(TargetsFailure::Failed)));
    assert_eq!(*read.targets(), Targets::Failed);
    assert!(!read.due(), "a failure alone reads nothing again");
    assert!(read.read_again());
    assert_eq!(*read.targets(), Targets::Reading);
    assert!(read.start());
    let Targets::Served(listed) = served("targets-thalamus-opencode2.json") else {
        unreachable!()
    };
    assert!(read.finish(Ok(listed.clone())));
    assert!(!read.finish(Ok(listed)), "the same list changes nothing");
    assert!(!read.read_again(), "a list that was read isn't read again");
    assert!(read.finish(Err(TargetsFailure::NotOffered)));
    assert_eq!(*read.targets(), Targets::Older);
}

/// Tiles that arrive while the choice is open keep the pick when it can
/// still be picked, and models are read under the runner Prefrontal names.
#[test]
fn the_choice_takes_tiles_that_arrive_while_it_is_open() {
    let mut lists = DestinationLists::default();
    let mut chooser = Chooser::new(Vec::new(), Some(opus()), &mut lists);
    assert_eq!(chooser.tile(), None);
    let tiles = served("targets-thalamus-opencode2.json").tiles(OPENCODE, "Clio");
    lists.want(&tiles);
    assert_eq!(
        lists.start_reads().collect::<Vec<_>>(),
        [
            (CLAUDE_CODE.into(), "thalamus-harness".into()),
            (MODEL_RUNNER.into(), "broca".into())
        ]
    );
    assert!(chooser.retarget(tiles.clone(), &mut lists));
    assert_eq!(chooser.tile().unwrap().harness, CLAUDE_CODE);
    assert!(!chooser.pick_tile(1, &mut lists), "Antigravity is dimmed");
    assert!(chooser.pick_tile(2, &mut lists));
    assert_eq!(chooser.tile().unwrap().harness, MODEL_RUNNER);
    assert!(!chooser.retarget(tiles, &mut lists), "the same tiles");
    let unavailable = served("targets-move-unavailable.json").tiles(OPENCODE, "Clio");
    assert!(chooser.retarget(unavailable, &mut lists));
    assert_eq!(
        chooser.tile().unwrap().harness,
        CLAUDE_CODE,
        "Model Runner can't be picked any more, so the first that can is"
    );
}
