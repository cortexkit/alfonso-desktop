//! A task routing picks for: the bars, the job tried, the models and the two
//! choices under them.

use super::super::automatic::{AGAIN, BELOW_BAR, DIFFICULTY_PART, SPEED};
use super::super::control::segment_part;
use super::super::models::{FOLD, rule_part};
use super::*;

/// Delegated work with the members the samples don't hold yet: two rows in
/// one step of difficulty, one of jobs that no model takes, and the last
/// step, which holds 100 too.
fn with_demand() -> Value {
    page_with(|page| {
        let task = row(page, "tasks", DELEGATED);
        task["description"] = json!("Coding and other jobs");
        task["typical_eq"] = json!(20);
        task["demand"] = json!([
            {"from_iq": 45, "to_iq": 49, "jobs": 30, "model": SOL},
            {"from_iq": 45, "to_iq": 49, "jobs": 20, "model": TERRA},
            {"from_iq": 90, "to_iq": 94, "jobs": 4, "model": null},
            {"from_iq": 95, "to_iq": 100, "jobs": 1, "model": OPUS}
        ]);
    })
}

fn simulation(change: impl FnOnce(&mut Value)) -> Value {
    let mut reply = sample(include_str!(
        "../../../../../../fixtures/route-settings-draft-3/simulate.reply.json"
    ));
    change(&mut reply);
    reply
}

/// The one job that was asked about since the last look. A value that was just
/// moved is asked about once it stands still, by the real clock.
#[track_caller]
fn job(rt: &mut Runtime<App>) -> (WindowId, u64, Value) {
    let began = std::time::Instant::now();
    let mut jobs = sent(rt).jobs;
    while jobs.is_empty() && began.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        rt.frame(0.02);
        jobs = sent(rt).jobs;
    }
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    jobs.remove(0)
}

fn rule(model: &str, task: &str, state: &str) -> Value {
    json!({"kind": "rule", "target": {"model": model}, "task": task, "state": state})
}

#[test]
fn the_page_names_the_task_and_offers_automatic_or_an_order() {
    let mut rt = opened(DELEGATED, &with_demand());
    for said in [
        words::ALL_TASKS,
        "Delegated work",
        "Coding and other jobs",
        words::WHO_GETS_WHICH,
    ] {
        assert!(says(&rt, said), "{said}");
    }
    press(&mut rt, &segment_part(MODE, 1));
    // The choice asked for shows at once, and takes no second press. The
    // raised segment's colour fades in.
    rt.frame(1.);
    let raised = |at: usize| element(&rt, &part(&rt, &segment_part(MODE, at))).fill;
    let picked = rt.state.palette.sheet;
    assert!(
        raised(1) == picked && raised(0) != picked,
        "{:?}, {:?} for {picked:?}",
        raised(0),
        raised(1)
    );
    press(&mut rt, &segment_part(MODE, 0));
    let mut ordered = sample(PAGE);
    row(&mut ordered, "tasks", DELEGATED)["choice"]["value"] = json!("order");
    let asked = answered(&mut rt, &ordered);
    assert_eq!(
        asked,
        json!({"kind": "task_choice", "task": DELEGATED, "choice": "order"})
    );
    assert!(says(&rt, words::YOUR_ORDER) && !says(&rt, words::WHO_GETS_WHICH));
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    press(&mut rt, ALL_TASKS);
    assert_eq!(at(&rt), None);

    // A task without a description, and one without the choice.
    go(&mut rt, "example.untitled");
    assert!(says(&rt, "example.untitled"));
    go(&mut rt, RESEARCH);
    let mode = part(&rt, MODE);
    assert!(!draws(&rt, &mode));
}

#[test]
fn every_step_of_difficulty_has_a_bar_in_its_models_colours() {
    let rt = opened(DELEGATED, &with_demand());
    let bars: Vec<String> = (0..20)
        .map(|at| spoken(&rt, &format!("bar-{at}")))
        .collect();
    assert_eq!(
        bars[9],
        "Difficulty 45 to 49: GPT-6.2 Sol (OpenAI) 30 jobs, GPT-6.1 Terra 20 jobs"
    );
    assert_eq!(bars[10], "Difficulty 50 to 54: no jobs");
    assert_eq!(bars[18], "Difficulty 90 to 94: No model 4 jobs");
    assert_eq!(bars[19], "Difficulty 95 to 100: Claude Opus 5.6 1 job");
    // The fuller step stands higher, and the smallest one still shows.
    let height = |at: usize| {
        let path = element(&rt, &part(&rt, &format!("bar-{at}"))).path;
        let inside = format!("{path}/");
        let parts = rt.elements().into_iter();
        parts
            .filter(|e| !e.exiting && e.path.starts_with(&inside))
            .map(|e| e.rect[3])
            .sum::<f32>()
    };
    for (at, high) in [(9, 84.), (10, 0.), (19, 2.)] {
        assert!((height(at) - high).abs() < 1., "{at}: {}", height(at));
    }
    // The knob stands under the difficulty it tries.
    let [x, ..] = element(&rt, &part(&rt, "bar-0")).rect;
    let [right, _, last, _] = element(&rt, &part(&rt, "bar-19")).rect;
    let [knob, _, wide, _] = knob(&rt);
    let tried = x + (right + last - x) * 0.8;
    assert!((knob + wide / 2. - tried).abs() < 1., "{knob}, not {tried}");
}

fn knob(rt: &Runtime<App>) -> [f32; 4] {
    let slider = element(rt, &part(rt, DIFFICULTY_PART)).path;
    let drawn = rt.elements().into_iter();
    let mut knob =
        drawn.filter(|e| e.path.starts_with(&slider) && e.key.as_deref() == Some("knob"));
    knob.next().expect("the slider has its knob").rect
}

/// Without the newer members their parts are left out, and nothing is asked.
#[test]
fn without_the_newer_members_there_are_no_bars_and_no_job_to_try() {
    let mut rt = opened(DELEGATED, &sample(PAGE));
    for absent in ["bar-0", DIFFICULTY_PART, "verdict"] {
        assert!(!draws(&rt, &part(&rt, absent)), "{absent}");
    }
    assert!(says(&rt, "up to 74") && says(&rt, "Anthropic \u{b7} 1 of 2 sign-ins ready"));
    assert!(
        says(&rt, "100") && !says(&rt, "up to 100"),
        "a reach with no room beside it holds only its number"
    );
    assert!(sent(&mut rt).jobs.is_empty());
    assert!(!says(&rt, words::NO_RECENT_JOBS));
    go(&mut rt, "prefrontal.sidekick");
    assert!(says(&rt, words::NO_RECENT_JOBS), "routing counted none");
}

#[test]
fn a_job_is_tried_at_the_served_judgment_with_the_draft() {
    let page = with_demand();
    let mut rt = opened(DELEGATED, &page);
    let (window, number, body) = job(&mut rt);
    let mut asked = json!({
        "base": page["base"], "edits": [], "task": DELEGATED, "iq": 80, "eq": 20
    });
    assert_eq!(body, asked);
    assert!(!draws(&rt, &part(&rt, "verdict")), "nothing is guessed");
    let answer = simulation(|reply| {
        reply["if_plan_runs_out"] = json!({
            "model": OPUS, "variant": null, "plan": "anthropic"
        });
    });
    simulated(&mut rt, window, number, Ok(answer));
    for said in [
        "A job of difficulty 80 goes to GPT-6.2 Sol (OpenAI)",
        "It is the cheapest model that is good enough and has quota. If OpenAI runs out: Claude \
         Opus 5.6.",
        "GPT-6.1 Terra: covers jobs up to 47",
    ] {
        assert!(says(&rt, said), "{said}");
    }

    // Keys move it by one, and the last answer stays with its own number.
    focus(&mut rt, DIFFICULTY_PART);
    push_with(&mut rt, Key::Right, Mods::default());
    push_with(&mut rt, Key::End, Mods::default());
    asked["iq"] = json!(81);
    let (_, number, body) = job(&mut rt);
    assert_eq!(body, asked, "one request is out at a time");
    assert!(says(
        &rt,
        "A job of difficulty 80 goes to GPT-6.2 Sol (OpenAI)"
    ));
    simulated(&mut rt, window, number, Ok(simulation(|_| {})));
    rt.update(|s, _| wire::rested(s));
    asked["iq"] = json!(100);
    let (_, number, body) = job(&mut rt);
    assert_eq!(body, asked, "the newest value wins");
    let nobody = simulation(|reply| {
        reply["pick"] = Value::Null;
        reply["refused"] = json!({"code": "nothing_good_enough"});
        reply["if_plan_runs_out"] = Value::Null;
    });
    simulated(&mut rt, window, number, Ok(nobody));
    assert!(says(&rt, "A job of difficulty 100 goes to no model"));
    assert!(says(
        &rt,
        "No allowed model is good enough. The job stops and says why."
    ));

    // The draft goes with the next question.
    press(&mut rt, &segment_part(SPEED, 1));
    answered(&mut rt, &page);
    let (_, _, body) = job(&mut rt);
    assert_eq!(body["edits"].as_array().unwrap().len(), 1);
}

#[test]
fn an_answer_that_doesnt_come_can_be_asked_for_again() {
    let mut rt = opened(DELEGATED, &with_demand());
    let (window, number, _) = job(&mut rt);
    simulated(&mut rt, window, number, Err(Failure::Unreachable));
    assert!(says(&rt, words::SIMULATION_FAILED));
    assert!(sent(&mut rt).jobs.is_empty());
    press(&mut rt, AGAIN);
    let (_, number, _) = job(&mut rt);
    simulated(&mut rt, window, number, Ok(simulation(|_| {})));
    assert!(!says(&rt, words::SIMULATION_FAILED));
    assert!(on(&rt, DIFFICULTY_PART));
}

/// Dragging the slider asks for what is under the pointer, and a drag given
/// up goes back to where it began.
#[test]
fn the_slider_follows_the_pointer_and_escape_takes_it_back() {
    let mut rt = opened(DELEGATED, &with_demand());
    sent(&mut rt);
    bring(&mut rt, DIFFICULTY_PART);
    let tried = |rt: &Runtime<App>| {
        crate::panes::settings::views(&rt.state, FIRST)
            .routing_page
            .task_page
            .difficulty()
    };
    let [x, y, w, h] = knob(&rt);
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(x - 60., y);
    settle(&mut rt, 3);
    let dragged = tried(&rt);
    assert!(dragged < 80, "{dragged}");
    push_with(&mut rt, Key::Escape, Mods::default());
    rt.pointer_up(x - 60., y);
    settle(&mut rt, 3);
    assert_eq!(tried(&rt), 80);
    assert_eq!(changes(&mut rt), Vec::<Value>::new(), "no setting changed");
}

#[test]
fn a_models_line_offers_its_rules_and_the_plans_own() {
    let page = sample(PAGE);
    let mut rt = opened(DELEGATED, &page);
    let opus = rule_part(OPUS);
    assert_eq!(
        spoken(&rt, &opus),
        "Claude Opus 5.6, Delegated work: Automatic"
    );
    press(&mut rt, &opus);
    // Opus has a rule of its own, so it can go back to its plan's.
    assert!(labelled(&rt, "Same as Anthropic").is_some());
    choose(&mut rt, 3);
    let mut named = page.clone();
    let cell = &mut row(&mut named, "models", OPUS)["tasks"][DELEGATED];
    cell["state"] = json!("named");
    cell["source"] = json!({"from": "plan", "id": "anthropic"});
    assert_eq!(
        spoken(&rt, &opus),
        "Claude Opus 5.6, Delegated work: Same as Anthropic"
    );
    assert_eq!(answered(&mut rt, &named), rule(OPUS, DELEGATED, "inherit"));

    // It is folded away now, with the models that were there before.
    assert!(!draws(&rt, &part(&rt, &opus)));
    assert_eq!(spoken(&rt, FOLD), "Show 6 models");
    press(&mut rt, FOLD);
    assert_eq!(spoken(&rt, FOLD), "Hide");
    assert_eq!(
        spoken(&rt, &opus),
        "Claude Opus 5.6, Delegated work: Only when named"
    );
    assert_eq!(
        spoken(&rt, &rule_part(LUNA)),
        "GPT-6 Luna, Delegated work: Never"
    );
    press(&mut rt, &rule_part(LUNA));
    assert!(labelled(&rt, "Same as OpenAI").is_some());
    // What stands already asks for nothing.
    choose(&mut rt, 2);
    assert_eq!(changes(&mut rt), Vec::<Value>::new());
    press(&mut rt, &rule_part(LUNA));
    choose(&mut rt, 0);
    assert_eq!(changes(&mut rt), [rule(LUNA, DELEGATED, "automatic")]);
}

/// A child's model that is never used is found again on the child's page,
/// and set back, always with the child's own id.
#[test]
fn a_childs_model_set_to_never_is_found_again_and_set_back() {
    let page = page_with(with_child);
    let mut rt = opened(RESEARCH, &page);
    assert!(says(&rt, words::PARTS_OF_TASK));
    press(&mut rt, &child_part(CHILD));
    assert_eq!(at(&rt), Some(CHILD));
    assert!(says(&rt, "Summary writer") && says(&rt, words::WHO_GETS_WHICH));
    let opus = rule_part(OPUS);
    press(&mut rt, &opus);
    choose(&mut rt, 2);
    let mut never = page.clone();
    row(&mut never, "models", OPUS)["tasks"][CHILD]["state"] = json!("never");
    assert_eq!(answered(&mut rt, &never), rule(OPUS, CHILD, "never"));
    assert!(!draws(&rt, &part(&rt, &opus)));
    press(&mut rt, FOLD);
    press(&mut rt, &opus);
    choose(&mut rt, 0);
    assert_eq!(answered(&mut rt, &page), rule(OPUS, CHILD, "automatic"));
    assert_eq!(
        spoken(&rt, &opus),
        "Claude Opus 5.6, Summary writer: Automatic"
    );
}

#[test]
fn a_rule_picked_by_key_returns_focus_to_the_closed_fold() {
    let page = page_with(|page| {
        page["models"]
            .as_array_mut()
            .unwrap()
            .retain(|model| model["id"] == OPUS);
    });
    let mut rt = opened(DELEGATED, &page);
    let opus = rule_part(OPUS);
    focus(&mut rt, ALL_TASKS);
    let tab = |rt: &mut Runtime<App>, stop: &str| {
        push_with(rt, Key::Tab, Mods::default());
        assert_eq!(focused(rt), Some(part(rt, stop)), "Tab must reach {stop}");
    };
    tab(&mut rt, &segment_part(MODE, 0));
    tab(&mut rt, &segment_part(MODE, 1));
    tab(&mut rt, &opus);
    push_with(&mut rt, Key::Enter, Mods::default());
    assert!(menu_open(&rt, FIRST));
    push_with(&mut rt, Key::Down, Mods::default());
    push_with(&mut rt, Key::Down, Mods::default());
    assert_eq!(focused(&rt).as_deref(), Some("menu-item-2"));
    push_with(&mut rt, Key::Enter, Mods::default());
    assert!(!menu_open(&rt, FIRST));
    assert_eq!(
        focused(&rt),
        Some(part(&rt, &opus)),
        "the rule waits for its reply"
    );
    let mut folded = page.clone();
    row(&mut folded, "models", OPUS)["tasks"][DELEGATED]["state"] = json!("never");
    assert_eq!(answered(&mut rt, &folded), rule(OPUS, DELEGATED, "never"));
    assert!(!draws(&rt, &part(&rt, &opus)));
    assert_eq!(focused(&rt), Some(part(&rt, FOLD)));
    for stop in [
        segment_part(BELOW_BAR, 0),
        segment_part(BELOW_BAR, 1),
        segment_part(SPEED, 0),
        segment_part(SPEED, 1),
    ] {
        tab(&mut rt, &stop);
    }
}

#[test]
fn a_rule_the_person_left_before_its_reply_leaves_the_keyboard_alone() {
    let page = page_with(|page| {
        page["models"]
            .as_array_mut()
            .unwrap()
            .retain(|model| model["id"] == OPUS);
    });
    let mut rt = opened(DELEGATED, &page);
    let opus = rule_part(OPUS);
    focus(&mut rt, &opus);
    push_with(&mut rt, Key::Enter, Mods::default());
    push_with(&mut rt, Key::Down, Mods::default());
    push_with(&mut rt, Key::Down, Mods::default());
    push_with(&mut rt, Key::Enter, Mods::default());
    push_with(&mut rt, Key::Tab, Mods::default());
    let next = segment_part(BELOW_BAR, 0);
    assert_eq!(focused(&rt), Some(part(&rt, &next)));
    let mut folded = page.clone();
    row(&mut folded, "models", OPUS)["tasks"][DELEGATED]["state"] = json!("never");
    assert_eq!(answered(&mut rt, &folded), rule(OPUS, DELEGATED, "never"));
    assert!(draws(&rt, &part(&rt, FOLD)) && !draws(&rt, &part(&rt, &opus)));
    assert_eq!(focused(&rt), Some(part(&rt, &next)));
}

#[test]
fn a_childs_models_are_found_again_also_when_all_are_never_used() {
    let page = page_with(|page| {
        with_child(page);
        for model in page["models"].as_array_mut().unwrap() {
            model["tasks"][CHILD]["state"] = json!("never");
            model["tasks"][CHILD]["source"] = json!({"from": "own"});
        }
    });
    let mut rt = opened(CHILD, &page);
    assert_eq!(spoken(&rt, FOLD), "Show 10 models");
    press(&mut rt, FOLD);
    let sol = rule_part(SOL);
    press(&mut rt, &sol);
    choose(&mut rt, 3);
    assert_eq!(answered(&mut rt, &page), rule(SOL, CHILD, "inherit"));
    press(&mut rt, &sol);
    choose(&mut rt, 0);
    assert_eq!(answered(&mut rt, &page), rule(SOL, CHILD, "automatic"));
}

#[test]
fn the_two_choices_under_the_models_send_the_tasks_own_change() {
    let page = sample(PAGE);
    let mut rt = opened(DELEGATED, &page);
    press(&mut rt, &segment_part(BELOW_BAR, 0));
    assert_eq!(changes(&mut rt), Vec::<Value>::new(), "it stands already");
    press(&mut rt, &segment_part(BELOW_BAR, 1));
    assert_eq!(
        answered(&mut rt, &page),
        json!({"kind": "below_bar", "task": DELEGATED, "action": "best_effort"})
    );
    // By key too.
    focus(&mut rt, &segment_part(SPEED, 1));
    push_with(&mut rt, Key::Enter, Mods::default());
    assert_eq!(
        changes(&mut rt),
        [json!({"kind": "speed", "task": DELEGATED, "speed": "fast"})]
    );
    assert_eq!(focused(&rt), Some(part(&rt, &segment_part(SPEED, 1))));
}

/// Hundreds of models build only the lines near sight.
#[test]
fn hundreds_of_models_stay_within_the_mounted_budget() {
    let page = page_with(|page| {
        let model = row(page, "models", SOL).clone();
        let models = page["models"].as_array_mut().unwrap();
        for at in 0..400 {
            let mut more = model.clone();
            more["id"] = json!(format!("openai/more-{at}"));
            more["name"] = json!(format!("More {at}"));
            if at % 2 == 0 {
                more["tasks"][DELEGATED]["state"] = json!("never");
            }
            models.push(more);
        }
    });
    let mut rt = opened(DELEGATED, &page);
    press(&mut rt, FOLD);
    let count = rt.elements().iter().filter(|e| !e.exiting).count();
    assert!(count <= 3_000, "{count} elements");
    // Its line isn't built before it comes near sight.
    let last = rule_part("openai/more-398");
    assert!(!draws(&rt, &part(&rt, &last)));
    bring(&mut rt, "line-openai/more-398");
    press(&mut rt, &last);
    choose(&mut rt, 0);
    assert_eq!(
        changes(&mut rt),
        [rule("openai/more-398", DELEGATED, "automatic")]
    );
}
