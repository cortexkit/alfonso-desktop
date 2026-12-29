//! Pictures of moving an Alfonso to another harness, one per state: the Harness
//! row at rest, choosing, refused, each kind of step, stuck, stopped and done,
//! and the chat's and the rail's line. They are set by hand from records shaped
//! like Prefrontal's pinned samples (`fixtures/harness-switch-app-v1`) and
//! never press a write.

use alfonso_core::panes::details_dialog::Page;
use alfonso_core::panes::details_dialog::harness::Chooser;
use alfonso_core::wire::harness_switch::{
    CLAUDE_CODE, FleetSwitch, Followed, MODEL_RUNNER, ModelRef, OPENCODE, PI, StartFailure, Switch,
    Target, targets_reply,
};
use alfonso_core::wire::head_model::{self, Selection};
use serde_json::json;

use crate::Scene;
use crate::shown::Shown;
use crate::state::App;

pub(crate) const SCENES: &[Scene] = &[
    ("harness-move-rest", rest),
    ("harness-move-pick", pick),
    ("harness-move-pick-runner", pick_runner),
    ("harness-move-pick-paid", pick_paid),
    ("harness-move-pick-labelled", pick_labelled),
    ("harness-move-keys-withheld", keys_withheld),
    ("harness-move-refused", refused),
    ("harness-move-turn", turn),
    ("harness-move-running", running),
    ("harness-move-waiting", waiting),
    ("harness-move-memory", memory),
    ("harness-move-stuck", stuck),
    ("harness-move-stopped", stopped),
    ("harness-move-done", done),
    ("harness-move-long", long),
    ("harness-move-chat-running", chat_running),
    ("harness-move-chat-waiting", chat_waiting),
    ("harness-move-chat-stuck", chat_stuck),
    // The choice as each of Prefrontal's pinned lists of targets gives it,
    // and the row at rest for the two lists that offer nowhere.
    ("harness-move-targets-opencode", targets_opencode),
    ("harness-move-targets-unavailable", targets_unavailable),
    ("harness-move-targets-runner", targets_runner),
    ("harness-move-targets-moving", targets_moving),
    ("harness-move-targets-runner-rest", targets_runner_rest),
    ("harness-move-targets-moving-rest", targets_moving_rest),
    // A move that leaves the older messages where they were written: the
    // choice before a first one and after it, the harnesses that can't open
    // those messages, and its own steps.
    ("harness-move-in-place-first", in_place_first),
    ("harness-move-in-place-again", in_place_again),
    ("harness-move-in-place-from-pi", in_place_from_pi),
    ("harness-move-in-place-refused", in_place_refused),
    ("harness-move-in-place-preparing", in_place_preparing),
    ("harness-move-in-place-closing", in_place_closing),
];

const SWITCH_ID: &str = "00000000000000000000000000000001";

fn opus() -> ModelRef {
    ModelRef {
        provider: "anthropic".into(),
        model: "claude-opus-5-5".into(),
    }
}

/// The details dialog of Clio on OpenCode with Claude Opus 5.5.
pub(in crate::dialog::details) fn begin(s: &mut App, long: bool) -> String {
    super::start(s, false, long);
    let id = super::super::opened(s, crate::state::SCENE)
        .unwrap()
        .agent()
        .to_owned();
    set_harness(s, &id, OPENCODE);
    let model = if long {
        ModelRef {
            provider: "anthropic".into(),
            model: "claude-opus-5-5-with-an-extraordinarily-long-unbroken-model-name".into(),
        }
    } else {
        opus()
    };
    if let Some(read) = s.data.details.by_agent.get_mut(&id) {
        read.head = Some((
            "thalamus-harness".into(),
            Selection {
                provider: model.provider,
                model: model.model,
                variant: Some("high".into()),
                service_tier: None,
            },
        ));
        read.runner_harness = Some(OPENCODE.into());
    }
    id
}

fn set_harness(s: &mut App, id: &str, harness: &str) {
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.harness = harness.into();
    }
    if let Some(row) = s.data.residences.rows.get_mut(id)
        && let Some(session) = row.residence.as_mut()
    {
        session.harness = harness.into();
    }
}

/// The fleet row's summary of the open move, which the rail reads.
fn summary(s: &mut App, id: &str, state: &str) {
    if let Some(row) = s.data.residences.rows.get_mut(id) {
        row.switch = Some(
            serde_json::from_value::<FleetSwitch>(json!({
                "switchId": SWITCH_ID, "state": state, "to": {"harness": CLAUDE_CODE}
            }))
            .unwrap(),
        );
    }
}

/// A move of Clio to Claude Code with Claude Opus 5.5, in Prefrontal's
/// record shape, with each step's state.
fn record(state: &str, steps: &[(&str, serde_json::Value)], cancellable: bool) -> Switch {
    let steps: Vec<_> = steps
        .iter()
        .map(|(name, step)| {
            let mut step = step.clone();
            step["name"] = json!(name);
            step
        })
        .collect();
    serde_json::from_value(json!({
        "switchId": SWITCH_ID,
        "agentId": "scene",
        "from": {"harness": OPENCODE, "model": {"provider": "anthropic", "model": "claude-opus-5-5"}},
        "to": {"harness": CLAUDE_CODE, "model": {"provider": "anthropic", "model": "claude-opus-5-5"}},
        "state": state,
        "steps": steps,
        "cancellable": cancellable,
        "startedAtMs": 0,
        "endedAtMs": null,
    }))
    .unwrap()
}

fn step(state: &str) -> serde_json::Value {
    json!({"state": state})
}

fn wrap_up(state: &str, until_ms: Option<i64>) -> serde_json::Value {
    let mut step = json!({
        "state": state,
        "progress": {"state": state, "wrapup": {"done_messages": 340, "total_messages": 880}},
    });
    if let Some(until) = until_ms {
        step["untilMs"] = json!(until);
    }
    step
}

/// The steps of a move to Claude Code, the first `done` done, then one in
/// `now`, then the rest not started.
fn steps(
    done: usize,
    now: serde_json::Value,
    failed: bool,
) -> Vec<(&'static str, serde_json::Value)> {
    const NAMES: [&str; 7] = [
        "hold",
        "wrap_up",
        "translate",
        "check",
        "move_memory",
        "first_view",
        "start",
    ];
    NAMES
        .iter()
        .enumerate()
        .map(|(at, name)| {
            let state = if at < done {
                step("done")
            } else if at == done {
                if failed { step("failed") } else { now.clone() }
            } else {
                step("pending")
            };
            (*name, state)
        })
        .collect()
}

fn follow(s: &mut App, id: &str, record: Switch) {
    Shown::quiet(&mut s.data.moves).followed.insert(
        id.into(),
        Followed {
            read: true,
            record: Some(record),
            started: None,
        },
    );
}

/// 14:30 on the scene's day, in the window's zone.
fn half_past_two(s: &App) -> i64 {
    let zone = s.zone();
    zone.at(s.model.now)
        .and_then(|now| now.date_naive().and_hms_opt(14, 30, 0))
        .and_then(|at| {
            use chrono::TimeZone;
            zone.from_local_datetime(&at).single()
        })
        .map_or(s.model.now, |at| at.timestamp_millis())
}

fn moving(
    s: &mut App,
    state: &str,
    steps: Vec<(&'static str, serde_json::Value)>,
    cancellable: bool,
) {
    let id = begin(s, false);
    summary(s, &id, state);
    let mut record = record(state, &steps, cancellable);
    record.agent_id = id.clone();
    follow(s, &id, record);
}

fn choices(models: &[(&str, &str)]) -> head_model::Choices {
    let models: Vec<_> = models
        .iter()
        .map(|(provider, model)| {
            json!({"provider": provider, "model": model, "service_tiers": ["standard"]})
        })
        .collect();
    let body = json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}});
    head_model::choices(body.to_string().as_bytes()).unwrap()
}

fn choosing(s: &mut App, long: bool, runner: bool) {
    let id = begin(s, long);
    let current = s.data.details.by_agent[&id]
        .head
        .as_ref()
        .map(|(_, selection)| ModelRef {
            provider: selection.provider.clone(),
            model: selection.model.clone(),
        });
    let mut claude = vec![
        ("anthropic", "claude-opus-5-5"),
        ("anthropic", "claude-sonnet-4-5"),
        ("anthropic", "claude-haiku-4-5"),
    ];
    if let Some(current) = &current {
        claude[0] = ("anthropic", current.model.as_str());
    }
    serve(s, OPENCODE, "targets-thalamus-opencode2.json");
    let opened = super::super::opened_mut(s, crate::state::SCENE).unwrap();
    opened
        .destinations
        .finish_read(CLAUDE_CODE, Ok(choices(&claude)));
    if runner {
        opened.destinations.finish_read(
            MODEL_RUNNER,
            Ok(choices(&[
                ("anthropic", "claude-opus-5-5"),
                ("openai", "gpt-6-2-sol"),
                ("openai", "gpt-6-2-astra"),
                ("openai", "gpt-6-1-terra"),
            ])),
        );
    }
    let tiles = opened.targets.targets().tiles(OPENCODE, "Clio");
    let mut chooser = Chooser::new(tiles, current, &mut opened.destinations);
    if runner {
        chooser.pick_tile(1, &mut opened.destinations);
        // The person stepped down to GPT-6.2 Sol.
        chooser.pick_model(3);
    }
    opened.change_page(Page::Harness(chooser));
}

/// Prefrontal's pinned list of move targets `name`, as its live reply
/// would carry it.
pub(crate) fn targets_sample(name: &str) -> Vec<Target> {
    let sample: serde_json::Value = serde_json::from_str(match name {
        "targets-agent-moving.json" => {
            include_str!("../../../../fixtures/harness-switch-targets-v1/targets-agent-moving.json")
        }
        "targets-model-runner.json" => {
            include_str!("../../../../fixtures/harness-switch-targets-v1/targets-model-runner.json")
        }
        "targets-move-unavailable.json" => include_str!(
            "../../../../fixtures/harness-switch-targets-v1/targets-move-unavailable.json"
        ),
        "targets-thalamus-opencode2.json" => include_str!(
            "../../../../fixtures/harness-switch-targets-v1/targets-thalamus-opencode2.json"
        ),
        "targets-sealed-first.json" => {
            include_str!("../../../../fixtures/harness-switch-targets-v2/targets-sealed-first.json")
        }
        "targets-sealed-again.json" => {
            include_str!("../../../../fixtures/harness-switch-targets-v2/targets-sealed-again.json")
        }
        "targets-sealed-from-pi.json" => include_str!(
            "../../../../fixtures/harness-switch-targets-v2/targets-sealed-from-pi.json"
        ),
        "targets-sealed-parts-unreadable.json" => include_str!(
            "../../../../fixtures/harness-switch-targets-v2/targets-sealed-parts-unreadable.json"
        ),
        other => panic!("no pinned targets sample {other}"),
    })
    .expect("a pinned targets sample");
    let live = json!({"result": sample["replies"][0]});
    targets_reply(Ok(live.to_string().into_bytes())).expect("the sample reads")
}

/// The open details take Prefrontal's pinned list `name` as their answer,
/// for an Alfonso on `from`, and want each offered harness's models.
fn serve(s: &mut App, from: &str, name: &str) {
    let opened = super::super::opened_mut(s, crate::state::SCENE).unwrap();
    opened.targets.finish(Ok(targets_sample(name)));
    let tiles = opened.targets.targets().tiles(from, "Clio");
    opened.destinations.want(&tiles);
}

/// The choice as Prefrontal's pinned list `name` gives it, for Clio on
/// `from`: Claude Code's models are read for the harness picked first.
fn served_choice(s: &mut App, from: &str, name: &str) {
    let id = begin(s, false);
    set_harness(s, &id, from);
    serve(s, from, name);
    let opened = super::super::opened_mut(s, crate::state::SCENE).unwrap();
    opened.destinations.finish_read(
        CLAUDE_CODE,
        Ok(choices(&[
            ("anthropic", "claude-opus-5-5"),
            ("anthropic", "claude-sonnet-4-5"),
            ("anthropic", "claude-haiku-4-5"),
        ])),
    );
    opened.destinations.finish_read(
        MODEL_RUNNER,
        Ok(choices(&[
            ("anthropic", "claude-opus-5-5"),
            ("openai", "gpt-6-2-sol"),
        ])),
    );
    let tiles = opened.targets.targets().tiles(from, "Clio");
    let chooser = Chooser::new(tiles, Some(opus()), &mut opened.destinations);
    opened.change_page(Page::Harness(chooser));
}

/// The Harness row at rest as Prefrontal's pinned list `name` leaves it,
/// for Clio on `from`.
fn served_rest(s: &mut App, from: &str, name: &str) {
    let id = begin(s, false);
    set_harness(s, &id, from);
    serve(s, from, name);
}

fn targets_opencode(s: &mut App) {
    served_choice(s, OPENCODE, "targets-thalamus-opencode2.json");
}

fn targets_unavailable(s: &mut App) {
    served_choice(s, OPENCODE, "targets-move-unavailable.json");
}

/// Every harness dimmed: the choice as it stands when Prefrontal's answer
/// arrives while it is open.
fn targets_runner(s: &mut App) {
    served_choice(s, MODEL_RUNNER, "targets-model-runner.json");
}

fn targets_moving(s: &mut App) {
    served_choice(s, OPENCODE, "targets-agent-moving.json");
}

fn targets_runner_rest(s: &mut App) {
    served_rest(s, MODEL_RUNNER, "targets-model-runner.json");
}

fn targets_moving_rest(s: &mut App) {
    served_rest(s, OPENCODE, "targets-agent-moving.json");
}

fn rest(s: &mut App) {
    begin(s, false);
}

fn pick(s: &mut App) {
    choosing(s, false, false);
}

pub(crate) fn pick_runner(s: &mut App) {
    choosing(s, false, true);
}

/// Choosing Model Runner, whose list folds the models paid per use under
/// their heading, with one of them picked, which opens the heading.
fn pick_paid(s: &mut App) {
    choosing(s, false, true);
    let opened = super::super::opened_mut(s, crate::state::SCENE).unwrap();
    let Page::Harness(chooser) = &mut opened.page else {
        return;
    };
    let mut list = choices(&[("anthropic", "claude-opus-5-5"), ("openai", "gpt-6-2-sol")]);
    list.models.extend(
        crate::dialog::agent_scenes::paid_models()
            .into_iter()
            .map(|model| serde_json::from_value(model).expect("a paid model reads")),
    );
    list.models
        .sort_by(|a, b| (&a.provider, &a.model).cmp(&(&b.provider, &b.model)));
    opened.destinations.finish_read(MODEL_RUNNER, Ok(list));
    chooser.list_changed(MODEL_RUNNER, &opened.destinations);
    // Fireworks' DeepSeek V3, second by provider and model, so the list
    // shows it under the heading without scrolling.
    chooser.pick_model(1);
}

/// Choosing Model Runner, whose list is empty because routing may not see the
/// company gateway's keys.
fn keys_withheld(s: &mut App) {
    crate::source::vault_access::sample(&mut s.data);
    choosing(s, false, true);
    let opened = super::super::opened_mut(s, crate::state::SCENE).unwrap();
    let Page::Harness(chooser) = &mut opened.page else {
        return;
    };
    let body = json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": [], "empty": {"reason": "keys_withheld", "categories": ["llm-gateway"]}}});
    let list = head_model::choices(body.to_string().as_bytes()).unwrap();
    opened.destinations.finish_read(MODEL_RUNNER, Ok(list));
    let mut tiles = chooser.tiles().iter();
    if let Some(at) = tiles.position(|tile| tile.harness == MODEL_RUNNER) {
        chooser.pick_tile(at, &mut opened.destinations);
    }
    chooser.list_changed(MODEL_RUNNER, &opened.destinations);
}

/// Choosing Model Runner where two providers offer GPT-6 Luna and two offer
/// Claude Opus 5.5, one of each billed by the token, with OpenAI Platform's
/// GPT-6 Luna picked: the sentence names it as its row does.
fn pick_labelled(s: &mut App) {
    use crate::dialog::agent_scenes::{LABELLED_MODELS, billed_choices};
    choosing(s, false, true);
    let opened = super::super::opened_mut(s, crate::state::SCENE).unwrap();
    let Page::Harness(chooser) = &mut opened.page else {
        return;
    };
    let mut models = LABELLED_MODELS.to_vec();
    models.push(("anthropic", "claude-opus-5-5", "subscription"));
    opened
        .destinations
        .finish_read(MODEL_RUNNER, Ok(billed_choices(&models)));
    chooser.list_changed(MODEL_RUNNER, &opened.destinations);
    // By provider and model: Anthropic's two, Anthropic Platform's, then
    // OpenAI's and OpenAI Platform's GPT-6 Luna.
    chooser.pick_model(4);
}

fn refused(s: &mut App) {
    choosing(s, false, false);
    if let Some(opened) = super::super::opened_mut(s, crate::state::SCENE)
        && let Page::Harness(chooser) = &mut opened.page
    {
        chooser.start();
        chooser.finish(Err(StartFailure::MoveUnavailable {
            modules: vec![
                "thalamus-harness".into(),
                "magic-context".into(),
                "aft".into(),
            ],
            retryable: false,
        }));
    }
}

fn turn(s: &mut App) {
    moving(s, "running", steps(0, step("waiting"), false), true);
}

fn running(s: &mut App) {
    moving(
        s,
        "running",
        steps(1, wrap_up("running", None), false),
        true,
    );
}

fn waiting(s: &mut App) {
    let until = half_past_two(s);
    moving(
        s,
        "running",
        steps(1, wrap_up("waiting", Some(until)), false),
        true,
    );
}

fn memory(s: &mut App) {
    moving(s, "running", steps(4, step("running"), false), false);
}

fn stuck(s: &mut App) {
    moving(s, "stuck", steps(5, step("running"), true), false);
}

fn stopped(s: &mut App) {
    let id = begin(s, false);
    let mut record = record("aborted", &steps(1, step("failed"), true), false);
    record.agent_id = id.clone();
    record.stopped = serde_json::from_value(json!({
        "code": "history_changed",
        "message": "A message reached its chat while its history was being summarized."
    }))
    .unwrap();
    follow(s, &id, record);
}

fn done(s: &mut App) {
    let id = begin(s, false);
    set_harness(s, &id, CLAUDE_CODE);
    let mut record = record("done", &steps(7, step("done"), false), false);
    record.agent_id = id.clone();
    follow(s, &id, record);
}

fn long(s: &mut App) {
    choosing(s, true, false);
}

/// The chat and the rail while a move runs, with no dialog over them.
fn chat_scene(s: &mut App, scene: fn(&mut App)) {
    scene(s);
    s.close_dialog(crate::state::SCENE);
}

fn chat_running(s: &mut App) {
    chat_scene(s, running);
}

fn chat_waiting(s: &mut App) {
    chat_scene(s, waiting);
}

fn chat_stuck(s: &mut App) {
    chat_scene(s, stuck);
}

fn in_place_first(s: &mut App) {
    served_choice(s, OPENCODE, "targets-sealed-first.json");
}

fn in_place_again(s: &mut App) {
    served_choice(s, OPENCODE, "targets-sealed-again.json");
}

fn in_place_from_pi(s: &mut App) {
    served_choice(s, PI, "targets-sealed-from-pi.json");
}

fn in_place_refused(s: &mut App) {
    served_rest(s, OPENCODE, "targets-sealed-parts-unreadable.json");
}

/// The steps of Prefrontal's pinned status `sample`, followed for Clio.
fn in_place_status(s: &mut App, sample: &str) {
    let id = begin(s, false);
    summary(s, &id, "running");
    let sample: serde_json::Value = serde_json::from_str(sample).unwrap();
    let mut record: Switch =
        serde_json::from_value(sample["replies"][0]["switch"].clone()).unwrap();
    record.agent_id = id.clone();
    follow(s, &id, record);
}

fn in_place_preparing(s: &mut App) {
    in_place_status(
        s,
        include_str!("../../../../fixtures/harness-switch-app-v2/status-seal-running.json"),
    );
}

fn in_place_closing(s: &mut App) {
    in_place_status(
        s,
        include_str!("../../../../fixtures/harness-switch-app-v2/status-leave.json"),
    );
}
