//! When routing is asked and which answers show: in two windows, while
//! nothing may be asked, and after a failure.

use alfonso_core::panes::settings::navigation::RoutingPlace;

use super::super::super::module;
use super::super::answer::{AGAIN, FAILED};
use super::*;
use crate::panes::settings::routing_page::tests::stage;
use crate::panes::settings::{Page as SettingsPage, go, settings_pane};

const B: &str = "simulation-b";

fn set(rt: &mut Runtime<App>, window: WindowId, act: impl FnOnce(&mut View) + 'static) {
    rt.update(move |s, _| change(s, window, act));
    settle(rt, 3);
}

/// The controls that take nothing while routing can't be asked.
fn controls(rt: &Runtime<App>) -> Vec<bool> {
    let parts = [
        TASK.to_owned(),
        Scale::Iq.part().to_owned(),
        Scale::Eq.part().to_owned(),
        example_part(0),
        MAP.to_owned(),
        plan_part("anthropic"),
    ];
    parts
        .iter()
        .map(|control| works(rt, &part(rt, control)))
        .collect()
}

/// Every request that is out, with a read of the page answered by `page`.
fn jobs_after_a_read(rt: &mut Runtime<App>, page: &Value) -> Vec<Asked> {
    let mut found = Vec::new();
    rt.update(|s, _| {
        for call in wire::calls(s) {
            match call {
                source::Request::Page(request) => wire::answer_page(s, request.id, page),
                source::Request::Simulation {
                    window,
                    number,
                    query,
                } => found.push((window, number, serde_json::to_value(&query).unwrap())),
                _ => {}
            }
        }
    });
    settle(rt, 3);
    found
}

/// Each window has its own task, values and pretended plans, and the
/// newest of its values win.
#[test]
fn two_windows_ask_apart() {
    let mut rt = shown_tab();
    rt.update(|s, _| s.open_test_window(B));
    in_window(&mut rt, Some(B), |s, tx| {
        let pane = settings_pane(s, Some(B)).expect("B shows Settings");
        go(s, pane, SettingsPage::Module(module().into()), tx);
        views_mut(s, Some(B)).routing = RoutingPlace::on(Tab::Simulation);
        *s.windows.get_mut(Some(B)).gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    let ids = rt.state.windows.ids();
    let [a, b] = ids[..] else {
        panic!("two windows")
    };
    let mut out = jobs_after_a_read(&mut rt, &sample(PAGE));
    out.extend(jobs(&mut rt));
    assert_eq!(out.len(), 1, "the first window has its answer: {out:?}");
    let (window, first, asked) = out.remove(0);
    assert_eq!((window, &asked["iq"]), (b, &json!(70)));

    set(&mut rt, b, |view| {
        view.task = Some("prefrontal.sidekick".into())
    });
    set(&mut rt, b, |view| view.out_of_quota = vec!["openai".into()]);
    for iq in [75, 80] {
        set(&mut rt, b, move |view| view.iq = iq.into());
    }
    assert_eq!(
        jobs(&mut rt),
        [],
        "one request of a window is out at a time"
    );
    job_answered(&mut rt, (b, first), &sample(SIMULATE));
    rt.update(|s, _| wire::rested(s));
    settle(&mut rt, 3);
    let (window, second, asked) = one_job(&mut rt);
    assert_eq!(window, b);
    assert_eq!(
        (&asked["task"], &asked["iq"], &asked["out_of_quota"]),
        (
            &json!("prefrontal.sidekick"),
            &json!(80),
            &json!(["openai"])
        )
    );
    let tried = |rt: &Runtime<App>, window| {
        let tried = rt.state.data.routing_page.tried(window).unwrap();
        (tried.reply.is_some(), tried.current)
    };
    assert_eq!(tried(&rt, b), (false, false), "an older answer never shows");
    job_answered(&mut rt, (b, second), &sample(OUT));
    assert_eq!([tried(&rt, a), tried(&rt, b)], [(true, true); 2]);
    // The first window is as it was.
    assert_eq!(at(&rt), point(70, 20));
    hears(&rt, "Task: Delegated work");
    hears(&rt, "Routing picks: GPT-6.2 Sol (OpenAI)");
}

/// The draft goes stale by a simulation's own answer. The last answer stays
/// until the page was read again after Discard.
#[test]
fn while_nothing_may_be_asked_the_last_answer_stays_and_the_controls_are_off() {
    let mut rt = on_tab(drafted());
    let asked = answered(&mut rt, &sample(SIMULATE));
    assert_eq!(asked["edits"], sample(PAGE_CHANGE)["edits"]);
    assert_eq!(controls(&rt), [true; 6]);
    let window = rt.state.windows.first_id();
    set(&mut rt, window, |view| view.iq = 75.into());
    let (_, number, _) = one_job(&mut rt);
    job_settled(&mut rt, (window, number), Err(wire::changed_settings()));

    assert_eq!(controls(&rt), [false; 6]);
    hears(&rt, "Routing picks: GPT-6.2 Sol (OpenAI)");
    assert!(!says(&rt, words::SIMULATION_FAILED));
    let before = at(&rt);
    let example = part(&rt, &example_part(2));
    click_on(&mut rt, &example);
    let (x, y) = on_map(&rt, 3, 3);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    set(&mut rt, window, |view| view.iq = 5.into());
    assert_eq!((at(&rt), before), (point(75, 20), point(75, 20)));
    assert_eq!(jobs(&mut rt), []);

    rt.update(|s, _| presses::discard(s, FIRST));
    settle(&mut rt, 3);
    let newer = with(PAGE, "/base", wire::newer_base());
    assert_eq!(jobs_after_a_read(&mut rt, &newer), []);
    let (_, number, asked) = one_job(&mut rt);
    assert_eq!((&asked["base"], &asked["iq"]), (&newer["base"], &json!(75)));
    let reply = with(SIMULATE, "/base", wire::newer_base());
    job_answered(&mut rt, (window, number), &reply);
    assert_eq!(controls(&rt), [true; 6]);
}

/// An answer worked out with another list of models than the page's isn't
/// shown. The page is read again, and the job is asked about once more.
#[test]
fn an_answer_with_another_catalog_isnt_shown() {
    let mut rt = shown_tab();
    let window = rt.state.windows.first_id();
    set(&mut rt, window, |view| view.iq = 90.into());
    let models = json!({"state": "ready", "id": "catalog-example-2", "version": "1041"});
    let mut other = with(SIMULATE, "/catalog", models.clone());
    other["pick"]["model"] = json!("anthropic/claude-opus-5-6");
    let (_, number, _) = one_job(&mut rt);
    job_answered(&mut rt, (window, number), &other);
    hears(&rt, "Routing picks: GPT-6.2 Sol (OpenAI)");
    assert_eq!(controls(&rt), [false; 6]);
    let page = with(PAGE, "/catalog", models);
    assert_eq!(jobs_after_a_read(&mut rt, &page), []);
    assert_eq!(answered(&mut rt, &other)["iq"], json!(90));
    hears(&rt, "Routing picks: Claude Opus 5.6");
    assert_eq!(controls(&rt), [true; 6]);
}

#[test]
fn a_failure_stands_beside_the_answer_and_can_be_tried_again() {
    let mut rt = shown_tab();
    let window = rt.state.windows.first_id();
    set(&mut rt, window, |view| view.eq = 60.into());
    let (_, number, asked) = one_job(&mut rt);
    job_settled(&mut rt, (window, number), Err(Failure::Unreachable));
    let (failed, again) = (part(&rt, FAILED), part(&rt, AGAIN));
    assert!(draws(&rt, &failed) && says(&rt, words::SIMULATION_FAILED));
    hears(&rt, "Routing picks: GPT-6.2 Sol (OpenAI)");
    assert_eq!(controls(&rt), [true; 6]);
    assert_eq!(jobs(&mut rt), [], "only a press asks again");
    click_on(&mut rt, &again);
    assert!(!draws(&rt, &failed) && !draws(&rt, &again));
    assert_eq!(answered(&mut rt, &sample(SIMULATE)), asked);
    assert!(!draws(&rt, &failed));
}

/// While Settings' own draft of the same settings holds a change, the four
/// tabs take nothing.
#[test]
fn a_change_in_advanced_turns_the_controls_off() {
    let mut rt = shown_tab();
    // The press is made where Advanced stands.
    let tab = |tab| tabs::tab_key(pane(&rt, FIRST), tab);
    let (advanced, simulation) = (tab(Tab::Advanced), tab(Tab::Simulation));
    click_on(&mut rt, &advanced);
    assert!(stage(&mut rt, FIRST, "/accounts/strategy", json!("sticky")));
    click_on(&mut rt, &simulation);
    // The page was out of sight, so it is read again.
    let mut out = jobs_after_a_read(&mut rt, &sample(PAGE));
    out.extend(jobs(&mut rt));
    let (window, number, _) = out.remove(0);
    job_answered(&mut rt, (window, number), &sample(SIMULATE));
    assert!(presses::advanced_in_use(&rt.state.data));
    assert!(says(&rt, words::FINISH_IN_ADVANCED));
    assert_eq!(controls(&rt), [false; 6]);
    hears(&rt, "Routing picks: GPT-6.2 Sol (OpenAI)");
}
