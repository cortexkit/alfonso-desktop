//! Stop in the call dialog's head for a running bash call: the same hold as
//! on the command's Shells row, through the input gate once, and the
//! answer's row heading the dialog.

use alfonso_core::gate::Gate;
use alfonso_core::panes::shells::stop_operation;

use super::*;
use crate::screen_tests::rect_of;
use crate::source::shells::StopCalls;

fn sent(rt: &Runtime<App>) -> Vec<Value> {
    crate::shown::Shown::peek(&rt.state.data.shells)
        .stop_calls
        .as_ref()
        .unwrap()
        .sent
        .clone()
}

fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
}

#[test]
fn a_running_calls_head_stops_its_command_after_the_whole_hold() {
    let mut rt = window();
    let (_watch, _output) = start(&mut rt);
    reached(&mut rt, |rt| rect_of(rt, "call-stop").is_some());
    // AFT stops it: its answer gives the row the watch would send next.
    let mut row = running_watch()["reply"][0]["rows"][0].clone();
    assert_eq!(row["task_id"], TASK);
    row["revision"] = json!(9);
    row["state"] = json!("ended");
    row["ended_at_ms"] = json!(row["started_at_ms"].as_i64().unwrap() + 12_000);
    row["exit"] = json!({"code": 137});
    row["end_reason"] = json!("killed");
    row["stopped_by"] = json!("person");
    let answer = serde_json::to_vec(&json!({"result": {"result": "stopped", "row": row}})).unwrap();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        // A hold runs only in the window the person has in front.
        *s.windows.first_mut().window_active = true;
        crate::shown::Shown::quiet(&mut s.data.shells).stop_calls = Some(StopCalls {
            sent: Vec::new(),
            reply: Box::new(move |_| Some(Ok(answer.clone()))),
        });
    });
    crate::gate::take_authorized();
    let stop = rect_of(&rt, "call-stop").unwrap();
    let (x, y) = (stop[0] + stop[2] / 2., stop[1] + stop[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    pass(&mut rt, 1.45);
    assert!(sent(&rt).is_empty(), "stopped before a second and a half");
    pass(&mut rt, 0.25);
    assert_eq!(sent(&rt), [json!({"task_id": TASK})]);
    assert_eq!(crate::gate::take_authorized(), [stop_operation(TASK)]);
    rt.pointer_up(x, y);
    reached(&mut rt, |rt| has_text(rt, "Stopped by you"));
    assert!(
        rect_of(&rt, "call-stop").is_none(),
        "Stop offered on an ended command"
    );
    pass(&mut rt, 1.);
    assert_eq!(sent(&rt).len(), 1);
    assert!(rt.state.windows.first().dialog.is_some());
}
