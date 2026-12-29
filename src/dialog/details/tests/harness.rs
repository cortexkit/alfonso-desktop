//! The Harness row in a window: opening it and its keys, the one start a
//! press sends, a refusal, Stop, Try again, and the move's watch, which runs
//! only while the Alfonso's details or chat are in sight. The rail's and the
//! chat's line follow the same move.

use alfonso_core::panes::details_dialog::harness as rules;
use alfonso_core::wire::harness_switch::{FleetSwitch, Switch};
use alfonso_core::wire::head_model::Selection;

use super::*;
use crate::dialog::details::harness as row;
use crate::source::agent_dialogs::switch;

const SAMPLES: &str = "fixtures/harness-switch-app-v1";

fn sample(name: &str) -> Value {
    let path = format!("{}/{SAMPLES}/{name}", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// A pinned record, as a watch notice or reply carries it.
fn record(name: &str) -> Value {
    sample(name)["replies"][0]["switch"].clone()
}

fn decoded(record: Value) -> Switch {
    serde_json::from_value(record).unwrap()
}

/// What the module answers in these tests: the models routing serves on
/// each harness, the watch's first notice, and `start` for a start.
struct Answers {
    watch: Value,
    start: Value,
    /// Prefrontal's answer to `agent.switch_targets`: a reply, or a
    /// refusal when it has a code.
    targets: Value,
    /// What it answers from the second read on, when that differs.
    targets_then: Option<Value>,
}

impl Default for Answers {
    fn default() -> Self {
        Self {
            watch: json!({"kind": "resync", "switch": null}),
            start: json!({"result": {"switchId": "00000000000000000000000000000001"}}),
            targets: targets_answer("targets-thalamus-opencode2.json"),
            targets_then: None,
        }
    }
}

/// Routing's lists, as its live reply carries them. Model Runner's also
/// offers a model paid for by the token, which routing marks.
fn models(harness: &str) -> Value {
    let models = match harness {
        "broca" => vec![("anthropic", "claude-opus-5-5"), ("openai", "gpt-6-2-sol")],
        _ => vec![
            ("anthropic", "claude-haiku-4-5"),
            ("anthropic", "claude-opus-5-5"),
            ("anthropic", "claude-sonnet-4-5"),
        ],
    };
    let mut models: Vec<_> = models
        .into_iter()
        .map(|(provider, model)| {
            json!({"provider": provider, "model": model, "service_tiers": ["standard"]})
        })
        .collect();
    if harness == "broca" {
        models.push(
            json!({"provider": "openrouter", "model": "qwen/qwen3-coder",
            "service_tiers": ["standard"], "billing": "per_token", "pin_only": true}),
        );
    }
    json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}})
}

/// The details window over Clio on OpenCode with Claude Opus 5.5, whose
/// module calls answer as `answers` says.
fn moving_window(answers: Answers) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window();
    let sent = calls.clone();
    let answers = Rc::new(RefCell::new(answers));
    let held = answers.clone();
    rt.update(|s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
            agent.name = "Clio".into();
            agent.harness = "opencode2".into();
        }
        if let Some(read) = s.data.details.by_agent.get_mut(&id) {
            read.head = Some((
                "thalamus-harness".into(),
                Selection {
                    provider: "anthropic".into(),
                    model: "claude-opus-5-5".into(),
                    variant: None,
                    service_tier: None,
                },
            ));
        }
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let answers = held.borrow();
            let reply = match op {
                Op::RoutingHeadChoices => models(params["harness"].as_str().unwrap()),
                Op::CoreAgentSwitchStatusWatch => answers.watch.clone(),
                Op::CoreAgentSwitchTargets if answers.targets.get("code").is_some() => {
                    sent.borrow_mut().push((op, params));
                    return Err(scenes::refusal(answers.targets.clone()));
                }
                Op::CoreAgentSwitchTargets => match &answers.targets_then {
                    Some(then) if sent.borrow().iter().any(|(sent, _)| *sent == op) => then.clone(),
                    _ => answers.targets.clone(),
                },
                Op::CoreAgentSwitchHarness if answers.start.get("code").is_some() => {
                    sent.borrow_mut().push((op, params));
                    return Err(scenes::refusal(answers.start.clone()));
                }
                Op::CoreAgentSwitchHarness => answers.start.clone(),
                Op::CoreAgentSwitchHarnessCancel | Op::CoreAgentSwitchStatus => {
                    json!({"result": {"switch": answers.watch["switch"]}})
                }
                _ => return default_reply(&sent, op, params),
            };
            sent.borrow_mut().push((op, params));
            Ok(reply.to_string().into_bytes())
        }));
    });
    settle(&mut rt, 2);
    (rt, id, calls)
}

fn chooser(rt: &Runtime<App>) -> &rules::Chooser {
    match &opened(&rt.state, crate::state::FIRST)
        .expect("the dialog is open")
        .page
    {
        Page::Harness(chooser) => chooser,
        _ => panic!("the Harness row isn't open"),
    }
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.key.as_deref() == Some(key)).is_some()
}

/// Gives the window the move as the watch would.
fn notice(rt: &mut Runtime<App>, id: &str, record: Value) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        let at_ms = s.app_clock_ms();
        switch::apply(&mut s.data, &id, Some(decoded(record)), at_ms);
    });
    settle(rt, 3);
}

fn open_row(rt: &mut Runtime<App>, id: &str) {
    show(rt, id);
    assert!(text(rt, "OpenCode 2"), "the row names its harness");
    assert!(text(rt, "Claude Opus 5.5"), "and its model");
    press(rt, row::MOVE);
    settle(rt, 3);
}

/// Model Runner has no model while the vault keeps a group of keys from
/// routing. Its button asks for that group once, and once routing may see the
/// keys the list is read again.
#[test]
fn withheld_keys_are_asked_for_where_the_list_is_empty() {
    use crate::source::vault_access;
    use alfonso_core::wire::access_request::{Answer, Permission};

    const ALLOW: &str = "details-harness-keys-withheld";
    const SENTENCE: &str = "AI Model Routing isn’t allowed to see your company gateway keys, so it can’t offer their models.";
    let (mut rt, id, calls) = moving_window(Answers::default());
    let allowed = Rc::new(std::cell::Cell::new(false));
    let (may_see, asked) = (allowed.clone(), calls.clone());
    rt.update(|s, _| {
        vault_access::sample(&mut s.data);
        s.data.vault_access.sent = Some(Vec::new());
        let mut others = s.data.agent_dialogs.calls.take().unwrap();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if may_see.get() || op != Op::RoutingHeadChoices || params["harness"] != "broca" {
                return others(op, params);
            }
            asked.borrow_mut().push((op, params));
            let empty = json!({"reason": "keys_withheld", "categories": ["llm-gateway"]});
            Ok(
                json!({"result": {"catalog_version": "41", "runner_module": "broca",
                "models": [], "empty": empty}})
                .to_string()
                .into_bytes(),
            )
        }));
    });
    let reads = |calls: &Calls| {
        let lists = sent(calls, Op::RoutingHeadChoices);
        lists.iter().filter(|on| on["harness"] == "broca").count()
    };
    open_row(&mut rt, &id);
    press(&mut rt, &row::tile_key(2));
    assert!(text(&rt, SENTENCE));
    assert_eq!(reads(&calls), 1);

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    press(&mut rt, ALLOW);
    let gateway = Permission::offered("striatum", "llm-gateway").unwrap();
    let asked = rt.state.data.vault_access.sent.as_ref().unwrap();
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].0, gateway);
    assert_eq!(reads(&calls), 1, "nothing was allowed yet");

    allowed.set(true);
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        vault_access::answered(&mut s.data, gateway, Answer::Given, now);
        s.wake_for_poll();
    });
    settle(&mut rt, 4);
    assert_eq!(reads(&calls), 2);
    assert!(text(&rt, "GPT-6.2 Sol") && !text(&rt, SENTENCE));
    assert!(!shows(&rt, ALLOW));
}

#[test]
fn the_destination_models_show_in_the_first_frame_of_each_pick() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    rt.update(|s, tx| open(s, &id, tx));
    // Prefrontal's list of targets answers first, and the model list of
    // each harness it offers is read next.
    let lists_read = |rt: &Runtime<App>| {
        opened(&rt.state, crate::state::FIRST).is_some_and(|dialog| {
            matches!(dialog.pack, Reading::Read(_))
                && matches!(dialog.targets.targets(), rules::Targets::Served(_))
                && !dialog.destinations.due()
        }) && sent(&calls, Op::RoutingHeadChoices).len() == 2
    };
    for _ in 0..12 {
        if lists_read(&rt) {
            break;
        }
        rt.frame(0.);
    }
    assert!(
        lists_read(&rt),
        "the dialog's first reads should have landed"
    );
    settle(&mut rt, 2);

    // Keep any later answers back so a read started by a pick can't hide
    // the loading notice before the frame is checked.
    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    let first_frame = |rt: &mut Runtime<App>, key: &str, model: &str| {
        click(rt, rect_of(rt, key).expect("the harness control is drawn"));
        assert!(
            !text(rt, rules::READING_MODELS),
            "picking {key} showed the loading notice in the first frame"
        );
        assert!(
            text(rt, model),
            "{model} should be drawn in the first frame"
        );
    };
    first_frame(&mut rt, row::MOVE, "Claude Haiku 4.5");
    // Antigravity, dimmed between the two, is passed over.
    first_frame(&mut rt, &row::tile_key(2), "GPT-6.2 Sol");
    first_frame(&mut rt, &row::tile_key(0), "Claude Haiku 4.5");
    key(&mut rt, Key::Escape);
    first_frame(&mut rt, row::MOVE, "Claude Haiku 4.5");
    assert_eq!(
        sent(&calls, Op::RoutingHeadChoices),
        [
            json!({"runner_module": "thalamus-harness", "harness": "claude-code"}),
            json!({"runner_module": "broca", "harness": "broca"}),
        ],
        "picking tiles or reopening the chooser queues no more reads"
    );
}

#[test]
fn arriving_harness_models_take_the_keyboard_only_from_the_empty_list_button() {
    for (on_button, active, keeps_model) in [
        (true, true, true),
        (true, true, false),
        (false, true, true),
        (true, false, true),
    ] {
        let (mut rt, id, _) = moving_window(Answers::default());
        let ready = Rc::new(std::cell::Cell::new(false));
        let released = ready.clone();
        rt.update(|s, _| {
            let mut other = s.data.agent_dialogs.calls.take().unwrap();
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op != Op::RoutingHeadChoices || params["harness"] != "claude-code" {
                    return other(op, params);
                }
                let mut reply = models("claude-code");
                if !released.get() {
                    reply["result"]["models"] = json!([]);
                    reply["result"]["empty"] = json!({"reason": "no_login_fits"});
                } else if !keeps_model {
                    reply["result"]["models"].as_array_mut().unwrap().remove(1);
                }
                Ok(serde_json::to_vec(&reply).unwrap())
            }));
        });
        open_row(&mut rt, &id);
        assert!(shows(&rt, row::MODELS_OPEN));
        let tile = row::tile_key(0);
        let field = if on_button { row::MODELS_OPEN } else { &tile };
        rt.update(|_, tx| tx.focus(field, true));
        settle(&mut rt, 2);
        assert_eq!(focused(&rt).as_deref(), Some(field));

        ready.set(true);
        rt.update(|s, tx| {
            *s.windows.first_mut().window_active = active;
            let now = crate::gate::now(s);
            opened_mut(s, tx.window_key())
                .unwrap()
                .destinations
                .retry_pending("claude-code", Some(now));
            s.wake_for_poll();
        });
        for _ in 0..12 {
            if shows(&rt, &row::model_key(0)) {
                break;
            }
            rt.frame(0.);
        }
        assert!(shows(&rt, &row::model_key(0)));
        let picked = usize::from(keeps_model);
        let target = row::model_key(picked);
        if !on_button {
            assert_eq!(focused(&rt).as_deref(), Some(field));
        } else if active {
            assert_eq!(focused(&rt).as_deref(), Some(target.as_str()));
            key(&mut rt, Key::Down);
            assert_eq!(focused(&rt), Some(row::model_key(picked + 1)));
            assert_eq!(chooser(&rt).model().unwrap().model, "claude-sonnet-4-5");
        } else {
            assert_ne!(focused(&rt).as_deref(), Some(target.as_str()));
        }
    }
}

#[test]
fn the_harness_row_opens_in_place_and_its_keys_pick_harness_and_model() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    open_row(&mut rt, &id);
    assert_eq!(chooser(&rt).tile().unwrap().harness, "claude-code");
    assert!(text(&rt, "Anthropic models"));
    assert!(text(&rt, "Every model"));
    assert!(text(&rt, rules::MODEL_NOW), "its model now is marked");
    assert_eq!(
        chooser(&rt).model().map(|model| model.model.as_str()),
        Some("claude-opus-5-5"),
        "its model now is picked"
    );
    assert!(text(&rt, "Move to Claude Code"));
    key(&mut rt, Key::Down);
    assert_eq!(
        chooser(&rt).model().map(|model| model.model.as_str()),
        Some("claude-sonnet-4-5")
    );
    key(&mut rt, Key::Right);
    assert_eq!(chooser(&rt).tile().unwrap().harness, "broca");
    assert!(text(&rt, "Move to Model Runner"));
    assert!(
        element(&rt, |e| e.text.as_deref().is_some_and(
            |words| words.ends_with("It can\u{2019}t move off Model Runner yet.")
        ))
        .is_some()
    );
    key(&mut rt, Key::Left);
    assert_eq!(chooser(&rt).tile().unwrap().harness, "claude-code");
    key(&mut rt, Key::Escape);
    assert!(matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Rows
    ));
    assert!(
        sent(&calls, Op::CoreAgentSwitchHarness).is_empty(),
        "keys alone send nothing"
    );
}

fn label(rt: &Runtime<App>, key: &str) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some(key)).and_then(|e| e.label)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.focused).and_then(|e| e.key)
}

/// Model Runner's model paid per use folds under its heading after the
/// plan's models. The arrows reach the heading and take the keyboard onto
/// it, → and ← open and close it there without leaving the harness, and
/// Return and a press open and close it too.
#[test]
fn models_paid_per_use_fold_under_a_heading_the_keys_open_and_close() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    open_row(&mut rt, &id);
    key(&mut rt, Key::Right);
    assert_eq!(chooser(&rt).tile().unwrap().harness, "broca");
    assert_eq!(
        label(&rt, row::PAID).as_deref(),
        Some("Paid per use, 1 model, closed")
    );
    assert!(!text(&rt, "Qwen3 Coder"), "it starts closed");

    rt.update(|_, tx| tx.focus(row::model_key(0), true));
    settle(&mut rt, 2);
    key(&mut rt, Key::Down);
    key(&mut rt, Key::Down);
    assert!(chooser(&rt).on_heading());
    assert_eq!(focused(&rt).as_deref(), Some(row::PAID));
    assert_eq!(
        chooser(&rt).model().map(|model| model.model.as_str()),
        Some("gpt-6-2-sol"),
        "the heading picks nothing"
    );
    key(&mut rt, Key::Right);
    assert_eq!(
        label(&rt, row::PAID).as_deref(),
        Some("Paid per use, 1 model, open")
    );
    assert!(text(&rt, "Qwen3 Coder"));
    assert_eq!(
        chooser(&rt).tile().unwrap().harness,
        "broca",
        "→ on the heading opens it and leaves the harness"
    );
    key(&mut rt, Key::Down);
    assert_eq!(
        chooser(&rt).model().map(|model| model.model.as_str()),
        Some("qwen/qwen3-coder")
    );
    key(&mut rt, Key::Up);
    key(&mut rt, Key::Left);
    assert!(!text(&rt, "Qwen3 Coder"), "← closes it");
    assert_eq!(chooser(&rt).tile().unwrap().harness, "broca");
    key(&mut rt, Key::Enter);
    assert!(text(&rt, "Qwen3 Coder"), "Return opens it");
    press(&mut rt, row::PAID);
    assert!(!text(&rt, "Qwen3 Coder"), "a press closes it");
    assert!(
        sent(&calls, Op::CoreAgentSwitchHarness).is_empty(),
        "opening and closing sends nothing"
    );
}

#[test]
fn a_start_press_sends_exactly_one_move_with_the_picked_harness_and_model() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    open_row(&mut rt, &id);
    key(&mut rt, Key::Down);
    crate::gate::take_authorized();
    press(&mut rt, row::START);
    let starts = sent(&calls, Op::CoreAgentSwitchHarness);
    assert_eq!(
        starts,
        [json!({"agentId": id, "harness": "claude-code",
            "model": {"provider": "anthropic", "model": "claude-sonnet-4-5"}})]
    );
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "one press, one start"
    );
    assert!(
        matches!(
            opened(&rt.state, crate::state::FIRST).unwrap().page,
            Page::Rows
        ),
        "an accepted start closes the choice"
    );
    assert!(text(&rt, "Moving to Claude Code"));
    assert!(!shows(&rt, row::START));
    settle(&mut rt, 4);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchHarness).len(),
        1,
        "nothing is sent again on its own"
    );
}

#[test]
fn a_start_cannot_leave_without_the_gate() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    open_row(&mut rt, &id);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    press(&mut rt, row::START);
    assert!(
        sent(&calls, Op::CoreAgentSwitchHarness).is_empty(),
        "a move left while the input gate refused its press"
    );
}

#[test]
fn program_change_setup_offer_keeps_the_destination_and_model_without_restarting() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    for reason in ["setup_required", "timeout"] {
        let (mut rt, id, calls) = moving_window(Answers {
            start: json!({"code": "operator_presence_unavailable", "message": "Verification unavailable",
                "detail": {"reason": reason}}),
            ..Answers::default()
        });
        rt.update(|s, _| setup::service_setup_required(s));
        open_row(&mut rt, &id);
        key(&mut rt, Key::Down);
        let picked = chooser(&rt).model().unwrap().clone();
        press(&mut rt, row::START);
        setup::wait_for(&mut rt, |rt| shows(rt, "details-harness-notice"));
        if reason == "timeout" {
            assert!(!shows(&rt, row::SET_UP_PROMPT));
        } else {
            setup::visit_sheet(&mut rt, row::SET_UP_PROMPT);
            rt.update(|s, _| setup::service_ready(s));
            setup::wait_for(&mut rt, |rt| !shows(rt, "details-harness-notice"));
            assert_eq!(chooser(&rt).tile().unwrap().harness, "claude-code");
            assert_eq!(chooser(&rt).model(), Some(&picked));
            assert!(chooser(&rt).can_start());
        }
        assert_eq!(sent(&calls, Op::CoreAgentSwitchHarness).len(), 1);
    }
}

#[test]
fn a_refusal_keeps_the_choice_and_both_buttons() {
    let sample = sample("start-move-unavailable.json");
    let refused = &sample["replies"][0];
    let (mut rt, id, calls) = moving_window(Answers {
        start: refused.clone(),
        ..Answers::default()
    });
    open_row(&mut rt, &id);
    press(&mut rt, row::START);
    let expected = "The move can’t start: Third-Party Harnesses, Context and Memory Manager and \
                    Agent Foundational Toolkit aren’t ready for it on this computer.";
    for _ in 0..12 {
        if text(&rt, expected) {
            break;
        }
        rt.frame(0.);
    }
    assert_eq!(sent(&calls, Op::CoreAgentSwitchHarness).len(), 1);
    assert!(text(&rt, expected), "the refusal names the missing modules");
    assert!(
        !text(&rt, refused["message"].as_str().unwrap()),
        "Prefrontal's own sentence is never shown"
    );
    assert!(matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Harness(_)
    ));
    assert!(shows(&rt, row::CANCEL), "Cancel stays");
    assert!(shows(&rt, row::START), "the start stays");
    assert!(chooser(&rt).can_start(), "and takes another press");
}

#[test]
fn stop_shows_only_while_a_stop_takes_effect_and_sends_one_cancel() {
    let running = record("status-check.json");
    let (mut rt, id, calls) = moving_window(Answers {
        watch: json!({"kind": "resync", "switch": running}),
        ..Answers::default()
    });
    show(&mut rt, &id);
    assert!(text(&rt, "Moving to Model Runner"));
    assert!(shows(&rt, row::STOP), "a running move offers Stop");
    assert!(!shows(&rt, row::MOVE));
    crate::gate::take_authorized();
    press(&mut rt, row::STOP);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchHarnessCancel),
        [json!({"switchId": "00000000000000000000000000000001"})]
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
    notice(&mut rt, &id, record("status-move-memory.json"));
    assert!(text(&rt, "Moving its memory"));
    assert!(
        !shows(&rt, row::STOP),
        "past the point of no return there is no Stop"
    );
}

#[test]
fn a_stuck_move_says_so_and_try_again_sends_the_same_move_once() {
    let stuck = record("status-stuck-source-advanced.json");
    let (mut rt, id, calls) = moving_window(Answers {
        watch: json!({"kind": "resync", "switch": stuck}),
        ..Answers::default()
    });
    show(&mut rt, &id);
    assert!(text(
        &rt,
        "The move didn\u{2019}t finish. Clio is paused until it does."
    ));
    assert!(text(&rt, rules::DIDNT_FINISH));
    press(&mut rt, row::TRY_AGAIN);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchHarness),
        [json!({"agentId": id, "harness": "claude-code",
            "model": {"provider": "anthropic", "model": "claude"}})]
    );
}

/// The page was closed while the move stopped. Opened the same evening, it
/// still says so, and the Fonso can be sent again.
#[test]
fn a_move_that_stopped_with_the_page_closed_says_so_when_it_opens() {
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/harness-switch-app-v2/status-aborted-step-refused.json"
    ))
    .unwrap();
    let stopped = recorded["replies"][0]["switch"].clone();
    let ended = stopped["endedAtMs"].as_i64().unwrap();
    for (hours, says) in [(3, true), (30, false)] {
        let (mut rt, id, _) = moving_window(Answers {
            watch: json!({"kind": "resync", "switch": stopped}),
            ..Answers::default()
        });
        let clock = Rc::new(std::cell::Cell::new(ended + hours * 60 * 60 * 1000));
        rt.update(|s, _| s.test_clock = Some(clock));
        show(&mut rt, &id);
        assert_eq!(
            text(&rt, stopped["stopped"]["message"].as_str().unwrap()),
            says,
            "{hours} h"
        );
    }
}

#[test]
fn the_watch_starts_with_the_dialog_and_ends_when_it_closes() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    assert!(
        sent(&calls, Op::CoreAgentSwitchStatusWatch).is_empty(),
        "no move is followed while nothing about it is in sight"
    );
    show(&mut rt, &id);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchStatusWatch),
        [json!({"agentId": id})]
    );
    assert!(rt.state.data.moves.watching(&id));
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    assert!(
        !rt.state.data.moves.watching(&id),
        "the watch ends when the dialog closes"
    );
    assert!(rt.state.data.moves.record(&id).is_none());
}

fn open_move(rt: &mut Runtime<App>, id: &str, open: bool) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        let summary: Option<FleetSwitch> = open.then(|| {
            serde_json::from_value(json!({"switchId": "00000000000000000000000000000001",
                "state": "running", "to": {"harness": "claude-code"}}))
            .unwrap()
        });
        crate::shown::ShownBy::apply_key(&mut s.data.residences, &id, |held| {
            held.rows.get_mut(&id).unwrap().switch = summary;
            true
        });
    });
    settle(rt, 3);
}

#[test]
fn the_rail_says_where_an_alfonso_moves_from_the_fleet_row() {
    let (mut rt, id, calls) = moving_window(Answers::default());
    rt.update(|s, _| *s.windows.first_mut().rail_open = true);
    settle(&mut rt, 2);
    let line = format!("rail-moving-{id}");
    assert!(!shows(&rt, &line));
    open_move(&mut rt, &id, true);
    let shown = element(&rt, |e| e.key.as_deref() == Some(line.as_str())).and_then(|e| e.text);
    assert_eq!(
        shown.as_deref(),
        Some("Moving to Claude Code"),
        "the rail's second line names where it moves"
    );
    assert!(
        sent(&calls, Op::CoreAgentSwitchStatus).is_empty(),
        "the rail reads only the fleet row"
    );
    open_move(&mut rt, &id, false);
    assert!(!shows(&rt, &line));
}

#[test]
fn a_chat_in_sight_follows_an_open_move_and_shows_its_line() {
    let running = record("status-wrap-up-waiting.json");
    let (mut rt, id, calls) = moving_window(Answers {
        watch: json!({"kind": "resync", "switch": running}),
        ..Answers::default()
    });
    assert!(
        rt.state
            .shown_chats(crate::state::FIRST)
            .iter()
            .any(|(subject, _)| subject.key() == id.as_str()),
        "the window shows Clio's chat"
    );
    assert!(sent(&calls, Op::CoreAgentSwitchStatusWatch).is_empty());
    open_move(&mut rt, &id, true);
    assert_eq!(sent(&calls, Op::CoreAgentSwitchStatusWatch).len(), 1);
    assert!(rt.state.data.moves.watching(&id));
    let line = element(&rt, |e| {
        e.text.as_deref().is_some_and(|words| {
            words.starts_with("Moving to Model Runner: Summarizing its history")
        })
    });
    assert!(line.is_some(), "the chat's line says how the move goes");
    open_move(&mut rt, &id, false);
    assert!(
        !rt.state.data.moves.watching(&id),
        "the watch ends with the move"
    );
}

/// The details of Clio on `harness`, whose `agent.switch_targets` answers
/// `targets`, opened and settled.
fn served_window(harness: &str, targets: Value) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = moving_window(Answers {
        targets,
        ..Answers::default()
    });
    let agent = id.clone();
    let harness = harness.to_owned();
    rt.update(move |s, _| {
        if let Some(agent) = s.model.agents.iter_mut().find(|row| row.id == agent) {
            agent.harness = harness;
        }
    });
    show(&mut rt, &id);
    settle(&mut rt, 3);
    (rt, id, calls)
}

fn tile_words(rt: &Runtime<App>) -> Vec<String> {
    chooser(rt)
        .tiles()
        .iter()
        .map(|tile| format!("{}: {}", tile.title, tile.under().unwrap_or("-")))
        .collect()
}

/// Four harnesses stand two beside two, so that every name is read whole.
#[test]
fn four_harnesses_stand_in_two_rows_with_whole_names() {
    let (mut rt, _, _) = served_window("pi", targets_answer("targets-sealed-from-pi.json"));
    press(&mut rt, row::MOVE);
    settle(&mut rt, 3);
    let tile = |at| rect_of(&rt, &row::tile_key(at)).expect("the tile is drawn");
    let tiles = [tile(0), tile(1), tile(2), tile(3)];
    let [first, beside, under, last] = tiles;
    assert!(first[1] == beside[1] && under[1] == last[1] && under[1] > first[1]);
    assert!(first[0] == under[0] && beside[0] == last[0] && first[2] == last[2]);
    let names = chooser(&rt).tiles().iter().map(|tile| tile.name());
    for name in names.collect::<Vec<_>>() {
        let drawn = rt.elements();
        let words = drawn.iter().filter(|e| e.text.as_deref() == Some(&*name));
        assert!(words.clone().count() > 0, "{name} is drawn");
        assert!(words.into_iter().all(|e| !e.text_cut), "{name} is cut");
    }
}

/// The choice draws exactly the targets Prefrontal lists but the harness
/// the Fonso runs on, each by Prefrontal's name and in its order, and reads
/// each offered one's models under the runner the list names.
#[test]
fn the_choice_draws_the_served_targets_of_a_fonso_on_opencode() {
    let (mut rt, _, calls) = served_window(
        "opencode2",
        targets_answer("targets-thalamus-opencode2.json"),
    );
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchTargets).len(),
        1,
        "the list is read once as the details open"
    );
    press(&mut rt, row::MOVE);
    assert_eq!(
        tile_words(&rt),
        [
            "Claude Code: Anthropic models",
            "Antigravity: Moving there isn\u{2019}t supported yet.",
            "Model Runner: Every model"
        ]
    );
    let drawn = |at| shows(&rt, &row::tile_key(at));
    assert!(drawn(2) && !drawn(3), "its own harness isn't drawn");
    assert_eq!(
        sent(&calls, Op::RoutingHeadChoices),
        [
            json!({"runner_module": "thalamus-harness", "harness": "claude-code"}),
            json!({"runner_module": "broca", "harness": "broca"}),
        ]
    );
    key(&mut rt, Key::Escape);
    press(&mut rt, row::MOVE);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchTargets).len(),
        1,
        "opening the choice again reads nothing; nothing is watched"
    );
}

/// Antigravity, which Third-Party Harnesses doesn't declare a move to, and
/// Model Runner, which isn't ready on this computer, are drawn dimmed with
/// why, and neither a press nor the keys can pick either.
#[test]
fn a_dimmed_target_cannot_be_chosen_by_pointer_or_keyboard() {
    let (mut rt, _, calls) =
        served_window("opencode2", targets_answer("targets-move-unavailable.json"));
    press(&mut rt, row::MOVE);
    assert_eq!(
        tile_words(&rt),
        [
            "Claude Code: Anthropic models",
            "Antigravity: Moving there isn\u{2019}t supported yet.",
            "Model Runner: Not available on this computer right now. Model Runner isn\u{2019}t \
             ready for it."
        ]
    );
    for at in [1, 2] {
        let dimmed = element(&rt, |e| {
            e.key.as_deref() == Some(row::tile_key(at).as_str())
        })
        .unwrap_or_else(|| panic!("the dimmed tile {at} is drawn"));
        let expected = tile_words(&rt)[at].replacen(": ", ", ", 1);
        assert_eq!(dimmed.label.as_deref(), Some(expected.as_str()));
        assert!(dimmed.disabled, "the dimmed tile {at} reads as unavailable");
        assert!(!dimmed.focusable, "the dimmed tile {at} takes no focus");
    }
    assert_eq!(
        sent(&calls, Op::RoutingHeadChoices),
        [json!({"runner_module": "thalamus-harness", "harness": "claude-code"})],
        "no model list is read for a harness that can't be picked"
    );

    for at in [1, 2] {
        let rect = dimmed_rect(&rt, at);
        click(&mut rt, rect);
        settle(&mut rt, 3);
        assert_eq!(chooser(&rt).tile().unwrap().harness, "claude-code", "{at}");
        assert!(text(&rt, "Move to Claude Code"), "{at}");
    }

    rt.update(|_, tx| tx.focus(row::tile_key(0), true));
    settle(&mut rt, 2);
    key(&mut rt, Key::Right);
    assert_eq!(
        chooser(&rt).tile().unwrap().harness,
        "claude-code",
        "\u{2192} passes over the dimmed tiles"
    );
    let dimmed = [row::tile_key(1), row::tile_key(2)];
    let on_dimmed = |rt: &Runtime<App>| focused(rt).is_some_and(|key| dimmed.contains(&key));
    assert!(!on_dimmed(&rt));
    key(&mut rt, Key::Tab);
    assert!(!on_dimmed(&rt), "Tab passes over the dimmed tiles");
    assert!(sent(&calls, Op::CoreAgentSwitchHarness).is_empty());
}

#[test]
fn a_common_refusal_stands_above_the_disabled_harness_choices() {
    let rt = crate::screen_tests::buttons::scene("harness-move-targets-moving", (1440., 900.));
    let elements = rt.elements();
    let mut reasons = elements
        .iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(rules::NOT_NOW));
    let reason = reasons.next().expect("the common refusal is drawn");
    assert!(reasons.next().is_none());
    let tiles: Vec<_> = (0..)
        .map(row::tile_key)
        .map_while(|key| {
            elements
                .iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some(&key))
        })
        .collect();
    assert!(tiles.len() > 1);
    for tile in tiles {
        assert!(tile.disabled && !tile.focusable);
        assert!(tile.rect[1] >= reason.rect[1] + reason.rect[3]);
        assert!(
            tile.label
                .as_deref()
                .is_some_and(|label| !label.contains(rules::NOT_NOW))
        );
    }
}

fn dimmed_rect(rt: &Runtime<App>, at: usize) -> [f32; 4] {
    rect_of(rt, &row::tile_key(at)).expect("the dimmed tile is drawn")
}

/// Once Third-Party Harnesses declares the move, Antigravity is offered
/// between Claude Code and Model Runner: a press and the arrows pick it,
/// its models are read under the runner the list names, and the
/// confirmation's last sentence says a move there can't be undone yet.
#[test]
fn an_offered_antigravity_can_be_picked_and_says_its_move_is_one_way() {
    let (mut rt, _, calls) = served_window(
        "opencode2",
        targets_answer("targets-antigravity-offered.json"),
    );
    press(&mut rt, row::MOVE);
    assert_eq!(
        tile_words(&rt),
        [
            "Claude Code: Anthropic models",
            "Antigravity: Gemini and Claude models",
            "Model Runner: Every model"
        ]
    );
    let confirmation = "Clio pauses while its whole history moves to a new chat on Antigravity \
                        with Claude Opus 5.5. Its memory goes with it. Then it carries on there. \
                        Messages you send meanwhile wait and arrive afterwards. It can\u{2019}t \
                        move off Antigravity yet.";
    let confirms =
        |rt: &Runtime<App>| element(rt, |e| e.text.as_deref() == Some(confirmation)).is_some();
    assert!(!confirms(&rt), "Claude Code is picked first");

    let rect = rect_of(&rt, &row::tile_key(1)).expect("the Antigravity tile is drawn");
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert_eq!(chooser(&rt).tile().unwrap().harness, "antigravity");
    assert!(text(&rt, "Move to Antigravity"));
    assert!(
        confirms(&rt),
        "the confirmation ends saying the move is one-way"
    );

    key(&mut rt, Key::Left);
    assert_eq!(chooser(&rt).tile().unwrap().harness, "claude-code");
    key(&mut rt, Key::Right);
    assert_eq!(
        chooser(&rt).tile().unwrap().harness,
        "antigravity",
        "\u{2192} reaches it from Claude Code"
    );
    assert!(confirms(&rt));
    assert!(
        sent(&calls, Op::RoutingHeadChoices)
            .contains(&json!({"runner_module": "thalamus-harness", "harness": "antigravity"})),
        "its models are read under the runner Prefrontal names"
    );
    assert!(
        sent(&calls, Op::CoreAgentSwitchHarness).is_empty(),
        "picking sends nothing"
    );
}

/// A Fonso on Model Runner: Prefrontal lists OpenCode 2, Claude Code and
/// Antigravity, none offered, so the row shows with Move disabled and the
/// first reason under it, worded for the whole move; a Fonso moving to
/// another computer likewise.
#[test]
fn when_nothing_is_offered_move_is_disabled_with_the_first_reason() {
    for (harness, sample, reason) in [
        (
            "broca",
            "targets-model-runner.json",
            rules::MOVE_NOT_SUPPORTED,
        ),
        (
            "opencode2",
            "targets-agent-moving.json",
            rules::MOVE_NOT_NOW,
        ),
    ] {
        let (mut rt, _, calls) = served_window(harness, targets_answer(sample));
        let blocked = element(&rt, |e| e.key.as_deref() == Some("details-harness-blocked"))
            .and_then(|e| e.text);
        assert_eq!(blocked.as_deref(), Some(reason), "{sample}");
        let control = element(&rt, |e| e.key.as_deref() == Some(row::MOVE))
            .unwrap_or_else(|| panic!("{sample}: the row shows Move"));
        assert!(control.disabled, "{sample}: Move can't be pressed");
        let rect = rect_of(&rt, row::MOVE).unwrap();
        click(&mut rt, rect);
        settle(&mut rt, 3);
        assert!(
            matches!(
                opened(&rt.state, crate::state::FIRST).unwrap().page,
                Page::Rows
            ),
            "{sample}: a press opens no choice"
        );
        assert!(
            sent(&calls, Op::RoutingHeadChoices).is_empty(),
            "{sample}: no model list is read for a harness that can't be picked"
        );
    }
}

/// An older Prefrontal refuses the read as an operation it doesn't know:
/// the app's own fixed tiles and rule stand, exactly as before the list.
#[test]
fn an_older_prefrontal_keeps_the_fixed_tiles_and_rule() {
    let unknown = json!({"code": "unknown_method", "message": "no such method"});
    let (mut rt, _, calls) = served_window("opencode2", unknown.clone());
    press(&mut rt, row::MOVE);
    assert_eq!(
        tile_words(&rt),
        ["Claude Code: Anthropic models", "Model Runner: Every model"]
    );
    assert_eq!(
        sent(&calls, Op::RoutingHeadChoices),
        [
            json!({"runner_module": "thalamus-harness", "harness": "claude-code"}),
            json!({"runner_module": "broca", "harness": "broca"}),
        ]
    );
    let (rt, _, _) = served_window("broca", unknown);
    assert!(
        !shows(&rt, row::MOVE),
        "a Fonso on Model Runner has no Harness row, as before"
    );
}

/// Any other failure leaves the row as the app's own rule has it, but the
/// choice is never filled from the fixed tiles: it says the list couldn't
/// be read, and Read again reads it once more.
#[test]
fn a_failed_read_offers_read_again_and_never_the_fixed_tiles() {
    let busy = json!({"code": "store_unavailable", "message": "busy"});
    let (mut rt, _, calls) = served_window("opencode2", busy);
    assert!(shows(&rt, row::MOVE), "the row shows by the app's own rule");
    press(&mut rt, row::MOVE);
    assert!(chooser(&rt).tiles().is_empty(), "no fixed tile stands in");
    assert!(text(&rt, rules::TARGETS_FAILED));
    assert!(!shows(&rt, row::START));
    assert!(sent(&calls, Op::RoutingHeadChoices).is_empty());
    // Prefrontal answers the next read.
    let seen = calls.clone();
    rt.update(move |s, _| {
        let mut earlier = s.data.agent_dialogs.calls.take().unwrap();
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| match op {
            Op::CoreAgentSwitchTargets => {
                seen.borrow_mut().push((op, params));
                Ok(targets_answer("targets-thalamus-opencode2.json")
                    .to_string()
                    .into_bytes())
            }
            _ => earlier(op, params),
        }));
    });
    press(&mut rt, row::READ_AGAIN);
    settle(&mut rt, 4);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchTargets).len(),
        2,
        "Read again reads the list once more"
    );
    assert_eq!(
        tile_words(&rt),
        [
            "Claude Code: Anthropic models",
            "Antigravity: Moving there isn\u{2019}t supported yet.",
            "Model Runner: Every model"
        ]
    );
    assert!(!shows(&rt, row::READ_AGAIN));
}

/// A list Prefrontal sends for details since closed, now showing another
/// Fonso, is dropped: the new opening shows only its own answer.
#[test]
fn a_list_for_details_no_longer_shown_is_dropped() {
    let (mut rt, id, _) = moving_window(Answers::default());
    let other = rt
        .state
        .model
        .agents
        .iter()
        .find(|agent| agent.id != id)
        .map(|agent| agent.id.clone())
        .expect("a second Fonso");
    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    rt.update(|s, tx| open(s, &id, tx));
    settle(&mut rt, 4);
    let first = rt
        .state
        .data
        .agent_dialogs
        .held_details_replies
        .as_ref()
        .map_or(0, Vec::len);
    assert!(first > 0, "the first details read their targets");
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    rt.update(|s, tx| open(s, &other, tx));
    settle(&mut rt, 4);
    // Only the first details' answers arrive.
    rt.update(move |s, _| {
        let held = s.data.agent_dialogs.held_details_replies.as_mut().unwrap();
        let stale: Vec<_> = held.drain(..first).collect();
        s.data.agent_dialogs.replies.extend(stale);
    });
    settle(&mut rt, 4);
    let dialog = opened(&rt.state, crate::state::FIRST).expect("the second details are open");
    assert_eq!(dialog.agent(), other);
    assert_eq!(
        *dialog.targets.targets(),
        rules::Targets::Reading,
        "the closed details' list never reached the open ones"
    );
}

/// The first move that leaves the older messages in place shows what
/// Prefrontal says about it under what the move does, and the one start
/// says that it was shown.
#[test]
fn a_first_move_in_place_shows_its_notice_and_says_so_in_the_start() {
    let answer = targets_answer("targets-sealed-first.json");
    let notice = answer["result"]["targets"][1]["notice"]
        .as_str()
        .unwrap()
        .to_owned();
    let (mut rt, id, calls) = served_window("opencode2", answer);
    press(&mut rt, row::MOVE);
    settle(&mut rt, 3);
    let place = |key: &str| {
        element(&rt, |e| e.key.as_deref() == Some(key))
            .unwrap()
            .rect
    };
    let (does, read) = (place("details-harness-sentence"), place(row::TO_READ));
    assert!(text(&rt, &notice));
    assert!(does[1] + does[3] <= read[1] && read[1] + read[3] <= place(row::START)[1]);
    press(&mut rt, row::START);
    assert_eq!(
        sent(&calls, Op::CoreAgentSwitchHarness),
        [
            json!({"agentId": id, "harness": "claude-code", "noticeShown": true,
            "model": {"provider": "anthropic", "model": "claude-opus-5-5"}})
        ]
    );
}

/// Opening the choice brings its buttons into sight, with everything there is
/// to read before the press above them, however low the row stood.
#[test]
fn opening_the_choice_brings_its_buttons_and_what_to_read_into_sight() {
    let answer = targets_answer("targets-sealed-first.json");
    let (mut rt, _, _) = served_window("opencode2", answer);
    rt.set_viewport((980., 640.), 1.);
    settle(&mut rt, 3);
    let place = |rt: &Runtime<App>, key: &str| rect_of(rt, key).expect(key);
    let open = place(&rt, row::MOVE);
    let seen = place(&rt, "dialog-content");
    assert!(
        open[1] + 400. > seen[1] + seen[3],
        "the choice wouldn't fit under the row where it stands"
    );
    press(&mut rt, row::MOVE);
    settle(&mut rt, 12);
    let seen = place(&rt, "dialog-content");
    for key in [
        row::TILES,
        "details-harness-sentence",
        row::TO_READ,
        row::START,
    ] {
        let part = place(&rt, key);
        assert!(
            part[1] >= seen[1] && part[1] + part[3] <= seen[1] + seen[3],
            "{key} at {part:?} is outside {seen:?}"
        );
    }
}

/// A start refused because the page didn't show the notice reads the list
/// once more, shows it, and leaves the next press to the person.
#[test]
fn a_missing_notice_is_read_and_shown_before_the_next_press() {
    let (mut rt, id, calls) = moving_window(Answers {
        targets: targets_answer("targets-sealed-again.json"),
        targets_then: Some(targets_answer("targets-sealed-first.json")),
        start: json!({"code": "switch_notice_required", "message": "recorded"}),
        ..Answers::default()
    });
    open_row(&mut rt, &id);
    assert!(!shows(&rt, row::TO_READ));
    press(&mut rt, row::START);
    for _ in 0..24 {
        if shows(&rt, row::TO_READ) {
            break;
        }
        rt.frame(0.);
    }
    assert!(shows(&rt, row::TO_READ), "the notice is there now");
    assert!(
        !shows(&rt, "details-harness-notice"),
        "and the refusal is gone"
    );
    assert_eq!(sent(&calls, Op::CoreAgentSwitchTargets).len(), 2);
    let starts = sent(&calls, Op::CoreAgentSwitchHarness);
    assert_eq!(starts.len(), 1, "nothing is sent again on its own");
    assert_eq!(starts[0].get("noticeShown"), None);
    // Start stays where it was: long enough that the next press on it is no
    // double press.
    super::seconds(&mut rt, 1.);
    press(&mut rt, row::START);
    let starts = sent(&calls, Op::CoreAgentSwitchHarness);
    assert_eq!(starts.len(), 2);
    assert_eq!(starts[1]["noticeShown"], json!(true));
}
