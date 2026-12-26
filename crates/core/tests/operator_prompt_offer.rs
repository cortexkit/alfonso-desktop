//! Rules for the "Set up…" offer and for the setup sheet when it runs only
//! the `operator_prompt` part. Until the standalone `operator-prompt-alone-*`
//! recordings are added, every stream here is cut from the `operator_prompt`
//! part's lines in whole-setup recordings of `fixtures/ck-setup-stream-v1*`
//! (with `start.mode` set to `operator_prompt`, `plan.parts` reduced to that
//! part's row, and `seq` numbered again from 1).

macro_rules! fixture {
    ($path:literal) => {
        include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/",
            $path
        ))
    };
}

use serde_json::{Value, json};

use alfonso_core::panes::setup::operator_prompt as rules;
use alfonso_core::panes::setup::{
    self as setup_rules, Act, PROTECTION_ON, Step, Weight, operation, protection_line,
};
use alfonso_core::setup::inputs::Entry;
use alfonso_core::setup::state::SetupState;
use alfonso_core::setup::{PartState, decode_line};
use alfonso_core::wire::projects::{PRESENCE_UNAVAILABLE, cannot_ask_words, presence_words};
use alfonso_core::wire::settings::lifecycle::OperatorPrompt;

fn replay(stdout: &str, lines: usize) -> SetupState {
    let mut state = SetupState::default();
    for line in stdout.lines().take(lines) {
        state.apply(decode_line(line.as_bytes()));
    }
    state
}

fn cut(whole: &str, summary_source: Option<&str>) -> String {
    join(&cut_json(whole, summary_source))
}

fn cut_json(whole: &str, summary_source: Option<&str>) -> Vec<Value> {
    let summary_text = summary_source.unwrap_or(whole);
    let summary: Value = summary_text
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find(|event: &Value| event["type"] == "summary")
        .expect("a summary line in the recording");
    let mut kept: Vec<Value> = Vec::new();
    for line in whole.lines() {
        let mut event: Value = serde_json::from_str(line).unwrap();
        match event["type"].as_str() {
            Some("start") => {
                event["mode"] = Value::String("operator_prompt".into());
                kept.push(event);
            }
            Some("plan") => {
                let rows: Vec<Value> = event["parts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|row| row["component"] == "operator_prompt")
                    .cloned()
                    .collect();
                assert_eq!(rows.len(), 1);
                event["parts"] = Value::Array(rows);
                event["total_download_bytes"] = json!(0);
                kept.push(event);
            }
            Some("question") if event["kind"] == "operator_prompt" => kept.push(event),
            Some("part") if event["component"] == "operator_prompt" => kept.push(event),
            Some("prompt" | "prompt_end") => kept.push(event),
            Some("summary") => kept.push(summary.clone()),
            Some("end") => kept.push(event),
            _ => {}
        }
    }
    number_seq(&mut kept);
    kept
}

fn number_seq(lines: &mut [Value]) {
    for (at, line) in lines.iter_mut().enumerate() {
        line["seq"] = json!(at + 1);
    }
}

fn join(lines: &[Value]) -> String {
    lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

fn prompt_from(value: Value) -> OperatorPrompt {
    serde_json::from_value(value).unwrap()
}

#[test]
fn service_offers_only_for_setup_required_with_capability() {
    let rule_missing = prompt_from(json!({
        "state": "setup_required", "reason": "rule_missing", "message": "Set it up."
    }));
    let rule_outdated = prompt_from(json!({
        "state": "setup_required", "reason": "rule_outdated",
        "message": "CortexKit can ask whether it's you only at this computer's own screen."
    }));
    let password_missing = prompt_from(json!({
        "state": "password_missing", "message": "No password."
    }));
    let not_possible = prompt_from(json!({
        "state": "not_possible", "reason": "root_user", "message": "Runs as root."
    }));
    let ready = prompt_from(json!({"state": "ready", "message": "Works."}));

    assert!(rules::service_offers(Some(&rule_missing), true));
    for prompt in [
        Some(&rule_outdated),
        Some(&password_missing),
        Some(&not_possible),
        Some(&ready),
        None,
    ] {
        assert!(!rules::service_offers(prompt, true), "{prompt:?}");
    }
    assert!(!rules::service_offers(Some(&rule_missing), false));
}

#[test]
fn sentences_with_and_without_the_button_follow_the_chosen_words() {
    let missing = prompt_from(json!({
        "state": "setup_required", "reason": "rule_missing",
        "message": "CortexKit can't ask whether it's you yet. Set it up with `ck setup operator-prompt`."
    }));
    let general = presence_words(PRESENCE_UNAVAILABLE).unwrap();

    for first in [general, "Workspace Garden was added without its folder."] {
        let (words, button) = rules::cannot_ask_line(first, Some(&missing), false);
        assert!(!button);
        assert_eq!(words, cannot_ask_words(first, Some(&missing)));
        assert!(words.contains("ck setup operator-prompt"));
        let (today_none, button_none) = rules::cannot_ask_line(first, None, false);
        assert!(!button_none && today_none == first);
    }

    let (words, button) = rules::cannot_ask_line(general, Some(&missing), true);
    assert!(button && words == general && !words.contains("ck setup"));

    let specific = "Workspace Garden was added without its folder.";
    let (words, button) = rules::cannot_ask_line(specific, Some(&missing), true);
    assert!(button);
    assert_eq!(
        words,
        format!("{specific} This computer can\u{2019}t check that it\u{2019}s you yet.")
    );
    assert!(!words.contains("ck setup") && !words.contains('`'));

    let said = "This computer can't ask whether it's you. On a computer with a screen, run ck setup operator-prompt, then try again. Nothing was sent.";
    let (words, button) = rules::confirmation_setup_line(said, true, true);
    assert!(button);
    assert_eq!(
        words,
        "This computer can\u{2019}t check that it\u{2019}s you yet, so nothing was changed."
    );
    for (setup_required, offer) in [(false, true), (true, false), (false, false)] {
        let (kept, button) = rules::confirmation_setup_line(said, setup_required, offer);
        assert!(!button && kept == said);
    }
}

#[test]
fn one_part_sheet_titles_and_endings_for_done_limited_and_not_now() {
    let done = cut(
        fixture!("ck-setup-stream-v1/operator-prompt-done.jsonl"),
        Some(fixture!(
            "ck-setup-stream-v1-0.25.37-pretag/protection-on.jsonl"
        )),
    );
    let question_state = replay(&done, 3);
    assert!(matches!(
        rules::step_for(Entry::OperatorPrompt, &question_state, None),
        Step::Question(_)
    ));

    let state = replay(&done, usize::MAX);
    let step = rules::step_for(Entry::OperatorPrompt, &state, None);
    let Step::OperatorPromptDone(part) = &step else {
        panic!("expected one-part done step, got {step:?}");
    };
    assert_eq!(
        part.text.as_deref(),
        Some("CortexKit can ask whether it's you.")
    );
    assert_eq!(
        setup_rules::title(&step).as_deref(),
        Some("This computer can ask you now.")
    );
    assert_eq!(
        protection_line(&state).as_deref(),
        Some(PROTECTION_ON),
        "the last page shows settings protection as after a setup"
    );
    let foot = rules::foot_for(Entry::OperatorPrompt, &step, false, false);
    assert_eq!(foot.buttons.len(), 1);
    assert_eq!(foot.buttons[0].label, "Done");
    assert_eq!(foot.buttons[0].act, Act::Close);
    assert_eq!(foot.buttons[0].weight, Weight::Primary);
    assert_eq!(foot.hints, vec![(&["Return"][..], "Done".to_owned())]);
    assert_eq!(foot.escape.1, Act::Close);
    assert_eq!(
        rules::step_for(Entry::RunAgain, &state, None),
        Step::Done,
        "other entries keep setup's ordinary Done step"
    );

    for (sample, state_part) in [
        ("operator-prompt-refused", PartState::Limited),
        ("operator-prompt-no-password", PartState::Limited),
        ("operator-prompt-not-now", PartState::NotNow),
    ] {
        let path = format!("ck-setup-stream-v1/{sample}.jsonl");
        let whole = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures")
                .join(&path),
        )
        .unwrap();
        let cut_stream = cut(&whole, None);
        let state = replay(&cut_stream, usize::MAX);
        let step = rules::step_for(Entry::OperatorPrompt, &state, None);
        let Step::OperatorPromptLimited(part) = &step else {
            panic!("{sample}: expected limited/not_now one-part step, got {step:?}");
        };
        assert_eq!(part.state, Some(state_part), "{sample}");
        assert!(part.text.as_deref().is_some_and(|text| !text.is_empty()));
        assert_eq!(setup_rules::title(&step), None, "{sample}");
        let foot = rules::foot_for(Entry::OperatorPrompt, &step, false, false);
        assert_eq!(foot.buttons.len(), 1, "{sample}");
        assert_eq!(foot.buttons[0].label, "Close");
        assert_eq!(foot.buttons[0].act, Act::Close);
        assert_eq!(foot.escape.1, Act::Close);
    }

    let mut keep_lines = cut_json(
        fixture!("ck-setup-stream-v1/operator-prompt-done.jsonl"),
        None,
    );
    keep_lines.retain(|line| line["type"] != "question");
    for line in &mut keep_lines {
        if line["type"] == "plan" {
            line["parts"][0]["action"] = json!("keep");
        }
    }
    number_seq(&mut keep_lines);
    let state = replay(&join(&keep_lines), usize::MAX);
    assert!(matches!(
        rules::step_for(Entry::OperatorPrompt, &state, None),
        Step::OperatorPromptDone(_)
    ));
}

#[test]
fn one_part_sheet_failure_pages_all_offer_try_again_and_old_ck_names_the_part() {
    let start = cut(
        fixture!("ck-setup-stream-v1/operator-prompt-done.jsonl"),
        None,
    );
    let first = start.lines().next().unwrap();
    let refusal: Vec<Value> = fixture!("ck-setup-stream-v1/choose-not-installed.jsonl")
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|line| line["type"] == "error" || line["type"] == "end")
        .collect();
    let mut lines = vec![serde_json::from_str::<Value>(first).unwrap()];
    lines.extend(refusal);
    lines.last_mut().unwrap()["exit_code"] = json!(2);
    number_seq(&mut lines);
    let refused_state = replay(&join(&lines), usize::MAX);
    let refused_step = rules::step_for(Entry::OperatorPrompt, &refused_state, None);
    assert!(matches!(refused_step, Step::Refused(error) if error.retry == Some(false)));
    assert_eq!(
        setup_rules::title(&refused_step).as_deref(),
        Some(setup_rules::DIDNT_RUN)
    );
    let foot = rules::foot_for(Entry::OperatorPrompt, &refused_step, false, true);
    let last = foot.buttons.last().expect("a button on failure foot");
    assert_eq!(last.label, "Try again");
    assert_eq!(last.act, Act::TryAgain);
    assert_eq!(last.weight, Weight::Primary);
    assert_eq!(foot.hints, vec![(&["Return"][..], "Try again".to_owned())]);
    assert_eq!(foot.escape.1, Act::Close);
    assert_eq!(
        operation::start(Entry::OperatorPrompt).target,
        "operator_prompt"
    );
    assert_eq!(
        operation::start(Entry::OperatorPrompt).kind,
        operation::START
    );

    let mut silent = SetupState::default();
    silent.process_ended(Some(1));
    let silent_step = rules::step_for(Entry::OperatorPrompt, &silent, None);
    assert_eq!(silent_step, Step::NoResult);
    assert_eq!(
        setup_rules::title(&silent_step).as_deref(),
        Some(setup_rules::NO_RESULT)
    );
    let foot = rules::foot_for(Entry::OperatorPrompt, &silent_step, false, false);
    assert_eq!(foot.buttons.len(), 1);
    assert_eq!(foot.buttons[0].act, Act::TryAgain);

    let mut old = SetupState::default();
    old.process_ended(Some(2));
    let old_step = rules::step_for(Entry::OperatorPrompt, &old, None);
    assert_eq!(old_step, Step::TooOld);
    assert_eq!(
        setup_rules::title(&old_step).as_deref(),
        Some(setup_rules::TOO_OLD)
    );
    assert_eq!(
        rules::too_old_note(Entry::OperatorPrompt),
        "Run ck setup operator-prompt in a terminal."
    );
    assert_eq!(
        rules::too_old_note(Entry::RunAgain),
        "Run ck setup in a terminal."
    );
    let foot = rules::foot_for(Entry::OperatorPrompt, &old_step, false, false);
    assert_eq!(foot.buttons.len(), 1);
    assert_eq!(foot.buttons[0].act, Act::Close);
}

#[test]
fn needs_administrator_page_copy_and_missing_command_and_nothing_missing_rules() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/ck-setup-stream-v1-0.25.39-pretag");
    let whole =
        std::fs::read_to_string(dir.join("operator-prompt-alone-needs-administrator.jsonl"))
            .unwrap();
    let state = replay(&whole, usize::MAX);
    let step = rules::step_for(Entry::OperatorPrompt, &state, None);
    let Step::OperatorPromptLimited(part) = &step else {
        panic!("expected limited step for needs-administrator, got {step:?}");
    };
    assert_eq!(
        setup_rules::title(&step),
        None,
        "the part's sentence is the page text with no extra heading above it"
    );
    assert_eq!(
        part.text.as_deref(),
        Some("Only an administrator of this computer can allow this. Ask one to do it.")
    );
    let command = rules::needs_admin_command(part).expect("command offered to copy");
    assert_eq!(command.split('\n').count(), 24);

    let foot = rules::foot_for(Entry::OperatorPrompt, &step, false, true);
    assert_eq!(foot.buttons.len(), 2, "Copy beside Close");
    assert_eq!(foot.buttons[0].label, rules::COPY);
    assert_eq!(foot.buttons[0].act, Act::CopyCommand);
    assert_eq!(foot.buttons[0].weight, Weight::Plain);
    assert_eq!(foot.buttons[1].label, "Close");
    assert_eq!(foot.buttons[1].act, Act::Close);
    assert_eq!(foot.buttons[1].weight, Weight::Primary);
    assert_eq!(
        foot.hints,
        vec![(&["Return"][..], "Close".to_owned())],
        "Return closes as on limited; Copy is pressed directly"
    );
    assert_eq!(foot.escape.1, Act::Close);

    // Missing `command`: sentence alone in the body rules, Close only in foot.
    let stripped: Vec<String> = whole
        .lines()
        .map(|line| {
            let mut v: Value = serde_json::from_str(line).unwrap();
            if v["type"] == "part" && v["state"] == "limited" {
                v.as_object_mut().unwrap().remove("command");
            }
            v.to_string()
        })
        .collect();
    let stripped = stripped.join("\n");
    let state = replay(&stripped, usize::MAX);
    let step = rules::step_for(Entry::OperatorPrompt, &state, None);
    let Step::OperatorPromptLimited(part) = &step else {
        panic!("expected limited step without command, got {step:?}");
    };
    assert!(rules::needs_admin_command(part).is_none());
    assert_eq!(
        part.text.as_deref(),
        Some("Only an administrator of this computer can allow this. Ask one to do it.")
    );
    let foot = rules::foot_for(Entry::OperatorPrompt, &step, false, true);
    assert_eq!(foot.buttons.len(), 1, "Close only when command missing");
    assert_eq!(foot.buttons[0].label, "Close");
    assert_eq!(foot.buttons[0].act, Act::Close);

    // Nothing-missing real sample: `keep` plan row, `done` part, Done button.
    let keep =
        std::fs::read_to_string(dir.join("operator-prompt-alone-nothing-missing.jsonl")).unwrap();
    let state = replay(&keep, usize::MAX);
    let step = rules::step_for(Entry::OperatorPrompt, &state, None);
    assert!(
        matches!(&step, Step::OperatorPromptDone(p) if p.text.as_deref() == Some("Everything is set up here already.")),
        "nothing-missing ends on done page, got {step:?}"
    );
    let foot = rules::foot_for(Entry::OperatorPrompt, &step, false, true);
    assert_eq!(foot.buttons.len(), 1);
    assert_eq!(foot.buttons[0].label, rules::DONE_BUTTON);
}
