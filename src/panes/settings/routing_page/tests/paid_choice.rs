//! The notice above the tab while no task can run by itself: one key and
//! two, by pointer and by keyboard, and its answer as a change of the draft.

use alfonso_core::panes::settings::routing_page::paid_choice::words as said;

use rune::accesskit::Toggled;

use super::super::paid_choice::answer_part;
use super::*;
use crate::dialog::paid_choice::scenes::{Keys, PLAN, SECOND, reply};

/// The page with `keys`, read.
fn page(keys: Keys) -> Runtime<App> {
    let mut rt = unread();
    answer(&mut rt, &reply(keys));
    rt.update(|s, _| settings_read(s));
    settle(&mut rt, 3);
    rt
}

/// Routing's recorded reply to the answer `on` for the scenes' plan.
fn answered(on: bool) -> Value {
    let cases: Value = serde_json::from_str(
        &include_str!("../../../../../fixtures/route-settings-page-v1.1/paid-choice.json")
            .replace("example-ai", PLAN),
    )
    .unwrap();
    cases[if on { "after-yes" } else { "after-no" }]["reply"]["result"].clone()
}

fn picked(rt: &Runtime<App>, plan: &str) -> Vec<Option<bool>> {
    [false, true]
        .map(|on| {
            let key = part(rt, &answer_part(plan, on));
            let tree = rt.accessibility_tree();
            let mut nodes = tree.nodes.iter().map(|(_, node)| node);
            nodes
                .find(|node| node.author_id() == Some(key.as_str()))
                .unwrap_or_else(|| panic!("{key} isn't drawn"))
                .toggled()
                .map(|toggled| toggled == Toggled::True)
        })
        .to_vec()
}

#[test]
fn one_paid_key_has_a_notice_whose_answers_change_the_draft() {
    let mut rt = page(Keys::One);
    assert!(says(&rt, said::NO_JOB_RUNS));
    assert!(says(
        &rt,
        "You have no subscription, and Fonsos may not use your OpenAI key by themselves yet. \
         Each use costs money."
    ));
    assert_eq!(picked(&rt, PLAN), [Some(false), Some(false)]);
    for on in [true, false] {
        let button = part(&rt, &answer_part(PLAN, on));
        click_on(&mut rt, &button);
        assert_eq!(picked(&rt, PLAN), [Some(!on), Some(on)], "at once");
        let mut query = None;
        rt.update(|s, _| {
            let (id, asked) = wire::page_asked(sent(s));
            query = Some(asked);
            wire::answer_page(s, id, &answered(on));
        });
        settle(&mut rt, 3);
        assert_eq!(
            query.unwrap()["change"],
            json!({"kind": "paid_choice", "plan": PLAN, "on": on})
        );
        // The notice stays until the answer is saved, for the other one.
        assert!(says(&rt, said::NO_JOB_RUNS));
        assert_eq!(picked(&rt, PLAN), [Some(!on), Some(on)]);
        assert!(holds(&rt), "Save saves it");
    }
    assert!(says(&rt, "OpenAI Platform: only when you pick the model."));
}

#[test]
fn two_paid_keys_have_a_line_each_and_work_by_keyboard() {
    let mut rt = page(Keys::Two);
    assert!(says(&rt, "OpenAI") && says(&rt, "Anthropic"));
    for plan in [SECOND, PLAN] {
        assert_eq!(picked(&rt, plan), [Some(false), Some(false)]);
    }
    let yes = part(&rt, &answer_part(SECOND, true));
    for _ in 0..60 {
        if focused(&rt).as_deref() == Some(yes.as_str()) {
            break;
        }
        push(&mut rt, Key::Tab);
    }
    assert_eq!(focused(&rt).as_deref(), Some(yes.as_str()));
    push(&mut rt, Key::Enter);
    assert_eq!(picked(&rt, SECOND), [Some(false), Some(true)]);
    assert_eq!(picked(&rt, PLAN), [Some(false), Some(false)]);
    let asked = asked(&mut rt).remove(0);
    assert_eq!(
        asked["change"],
        json!({"kind": "paid_choice", "plan": SECOND, "on": true})
    );
}

#[test]
fn there_is_no_notice_while_tasks_can_run() {
    let rt = page(Keys::Another);
    assert!(!says(&rt, said::NO_JOB_RUNS));
}
