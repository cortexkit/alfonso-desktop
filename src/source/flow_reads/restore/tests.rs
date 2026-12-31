use std::time::{Duration, Instant};

use alfonso_core::{gate::Gate, model::Source};
use rune::Runtime;
use serde_json::{Value, json};

use super::*;
use crate::{
    screen_tests::{click, rect_of, window_of},
    views::Component,
};

fn cases() -> Vec<Value> {
    serde_json::from_slice(include_bytes!(
        "../../../../fixtures/restore-receipts-v1-pretag/cases.json"
    ))
    .unwrap()
}

fn window(offer: bool) -> (Runtime<App>, Arc<super::super::replay::Replay>, Value) {
    let mut rt = window_of((1440., 900.));
    let recorded = cases().remove(1);
    let pending = recorded["pending"].clone();
    let replay = super::super::replay::Replay::new(move |op, _| {
        Some(Ok(match op {
            Op::BasalFlowRestoreStatus => json!({"result": pending}),
            Op::BasalFlowRestoreResume => return None,
            Op::BasalFlowOverviewWatch => json!({"flows": []}),
            Op::BasalFlowOverview => json!({"result": {"flows": []}}),
            Op::BasalFlowTemplates => json!({"result": {"templates": []}}),
            _ => return None,
        }
        .to_string()
        .into_bytes()))
    });
    let mut live = Live::for_avatar_benchmark(Arc::new(|| {}));
    live.flow_reads.replay = Some(replay.clone());
    rt.update(|s, _| {
        crate::panes::flows::scenes::story(s, "rest");
        s.model.source = Source::Live;
        Shown::quiet(&mut s.data.flow_restore).advertised = Some((
            1,
            Offered {
                status: offer,
                resume: offer,
            },
        ));
        *s.live = Some(live);
    });
    rt.window_focus(true);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    (rt, replay, recorded)
}

fn until(rt: &mut Runtime<App>, want: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !want(rt) {
        assert!(
            Instant::now() < deadline,
            "the expected restore review state did not arrive"
        );
        rt.frame(0.);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn switch_on(rt: &Runtime<App>) -> Option<[f32; 4]> {
    let pane = rt
        .state
        .shown_panes(crate::state::FIRST)
        .into_iter()
        .find(|(_, kind)| *kind == Component::Flows)?
        .0;
    rect_of(rt, &format!("flow-restore-{pane}-here-switch-on"))
}

#[test]
fn restore_press_records_one_exact_choice_and_a_second_press_while_waiting_does_not_send() {
    let (mut rt, replay, recorded) = window(true);
    until(&mut rt, |rt| switch_on(rt).is_some());
    let rect = switch_on(&rt).unwrap();
    click(&mut rt, rect);
    let write = (Op::BasalFlowRestoreResume, recorded["submit"].clone());
    until(&mut rt, |_| replay.held().contains(&write));
    let rect = switch_on(&rt).unwrap();
    click(&mut rt, rect);
    assert_eq!(
        replay
            .asked()
            .into_iter()
            .filter(|(op, _)| *op == write.0)
            .collect::<Vec<_>>(),
        std::slice::from_ref(&write)
    );
    let [press]: [alfonso_core::gate::Operation; 1] = crate::gate::take_authorized()
        .try_into()
        .expect("only one press admitted");
    assert_eq!(press.kind, write.0.name());
    assert_eq!(press.choice, "switch_back_on");
    replay.release(
        write.0,
        &write.1,
        Ok(recorded["receipt"].to_string().into_bytes()),
    );
    until(&mut rt, |rt| switch_on(rt).is_none());
}

#[test]
fn restore_review_replaced_between_pointer_down_and_up_does_not_send() {
    let (mut rt, replay, mut recorded) = window(true);
    until(&mut rt, |rt| switch_on(rt).is_some());
    let [x, y, w, h] = switch_on(&rt).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    rt.update(|s, _| {
        Shown::apply(&mut s.data.flow_restore, |reviews| {
            reviews.update(None, |entry| {
                entry.event(Event::Refresh);
                let order = entry.pending.pop().unwrap();
                recorded["pending"]["restore"]["review_id"] = "new-review".into();
                entry.take_answer(
                    entry.endpoint.as_ref().unwrap().route,
                    order.number,
                    End::Answer(recorded["pending"].to_string().into_bytes()),
                );
            })
        });
    });
    rt.frame(0.);
    rt.pointer_up(x, y);
    rt.frame(0.);
    assert!(switch_on(&rt).is_some());
    assert!(
        !replay
            .asked()
            .iter()
            .any(|(op, _)| *op == Op::BasalFlowRestoreResume)
    );
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn restore_without_an_offer_has_no_card_and_sends_no_restore_request() {
    let (mut rt, replay, _) = window(false);
    until(&mut rt, |_| {
        replay
            .asked()
            .iter()
            .any(|(op, _)| *op == Op::BasalFlowOverview)
    });
    assert!(switch_on(&rt).is_none());
    assert!(
        !replay
            .asked()
            .iter()
            .any(|(op, _)| matches!(op, Op::BasalFlowRestoreResume | Op::BasalFlowRestoreStatus))
    );
}
