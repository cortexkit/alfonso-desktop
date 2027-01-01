//! Try again on a stopped row whose answer never came: the row may be going on
//! all the same, and only a read of the import tells.

use super::*;

const NOT_FAILED: &str =
    include_str!("../../../../fixtures/import-run-app-v1/retry-row-not-failed.json");
const CHECKING: &str = "Checking whether it goes on…";
const FAILED: &str = "Try again didn’t go through. Try again in a moment.";

/// What a read of the import answers; none while it can't be read.
type Status = Arc<Mutex<Option<Value>>>;

/// The recorded import with the row stopped, and the others done.
fn stopped() -> Value {
    let mut run = stopped_copy(true);
    for at in [0, 1] {
        run["rows"][at]["state"] = json!("done");
    }
    run
}

/// The same with its last row as `state` says, in an import that is `run`.
fn turned(run: &str, state: &str) -> Value {
    let mut turned = stopped();
    turned["state"] = json!(run);
    turned["rows"][2]["state"] = json!(state);
    turned["rows"][2]["stopped"] = Value::Null;
    turned
}

/// The sheet on the stopped import, where Try again gets `refusal`, or no
/// answer at all.
fn sheet(refusal: Option<&'static str>) -> (Runtime<App>, Sent, Status) {
    let (mut rt, sent) = window(Stage::Import, Some(stopped()), Watch::Run(stopped()));
    let status = Status::default();
    let (log, says) = (sent.clone(), status.clone());
    rt.update(move |s, _| {
        opened_mut(s, crate::state::FIRST).unwrap().run = Some(recorded_import());
        Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
            log.lock().unwrap().push((op, params.clone()));
            let run = says.lock().unwrap().clone();
            match (op, run) {
                (Op::CoreImportRetry, _) => {
                    refusal.map_or_else(|| Err(CallError::OutcomeUnknown("gone".into())), refused)
                }
                (Op::CoreImportStatus | Op::CoreImportWatch, None) => {
                    Err(CallError::OutcomeUnknown("gone".into()))
                }
                (_, Some(run)) => answer(op, params, &Watch::Run(run)),
                (_, None) => answer(op, params, &Watch::Unknown),
            }
        }));
    });
    settle(&mut rt, 4);
    sent.lock().unwrap().clear();
    (rt, sent, status)
}

fn says(rt: &Runtime<App>) -> String {
    label_of(rt, &row_key("r-hook")).expect("the row")
}

fn pass(rt: &mut Runtime<App>, seconds: f64) {
    rt.update(move |s, _| s.gate_clock += seconds);
    rt.frame(seconds);
    settle(rt, 4);
}

/// Prefrontal took the retry and its answer got lost. The row says that it is
/// being looked at, the import is read until it answers and is then followed
/// to its end, and the retry went once.
#[test]
fn a_try_again_whose_answer_got_lost_is_read_back_and_followed() {
    for refusal in [None, Some(NOT_FAILED)] {
        let (mut rt, sent, status) = sheet(refusal);
        press(&mut rt, &row_button_key("r-hook"));
        assert!(says(&rt).ends_with(CHECKING), "{}", says(&rt));
        assert_eq!(sent_of(&sent, Op::CoreImportStatus).len(), 1);
        assert!(reads_due(&rt.state).is_some_and(|due| !due.is_zero()));
        // Nothing goes while it isn't known, whoever presses again.
        press(&mut rt, &row_button_key("r-hook"));
        rt.update(|s, tx| {
            if let Some(press) =
                opened(s, tx.window_key()).and_then(|sheet| retry_model::press(s, sheet, "r-hook"))
            {
                press.send(s, tx);
            }
        });

        *status.lock().unwrap() = Some(turned("running", "running"));
        pass(&mut rt, 6.);
        assert_eq!(
            sent_of(&sent, Op::CoreImportStatus)[..2],
            [
                json!({"importId": recorded_import()}),
                json!({"importId": recorded_import()})
            ]
        );
        let line = says(&rt);
        assert!(!line.contains(CHECKING) && !line.contains(FAILED), "{line}");
        assert!(rect_of(&rt, &row_button_key("r-hook")).is_none());
        assert_eq!(sent_of(&sent, Op::CoreImportWatch).len(), 1, "followed");
        assert_eq!(reads_due(&rt.state), None);
        assert_eq!(
            sent_of(&sent, Op::CoreImportRetry),
            [json!({"importId": recorded_import(), "rowId": "r-hook"})]
        );
    }
}

/// The chat was in by the time the read answered: the row is ready, and what
/// was scanned before it came is scanned again.
#[test]
fn a_chat_that_finished_meanwhile_is_ready() {
    let (mut rt, sent, status) = sheet(None);
    *status.lock().unwrap() = Some(turned("done", "done"));
    press(&mut rt, &row_button_key("r-hook"));
    settle(&mut rt, 4);
    assert!(
        says(&rt).ends_with("Ready · its chat continues here"),
        "{}",
        says(&rt)
    );
    assert_eq!(sent_of(&sent, Op::CoreImportRetry).len(), 1);
    assert_eq!(sent_of(&sent, Op::CoreImportWatch).len(), 0, "it is over");
    assert_eq!(sent_of(&sent, Op::McImportScan).len(), 1);
}

/// The read shows the row as stopped as before, so the retry didn't go through
/// and the button is there for another press.
#[test]
fn a_row_that_still_stands_as_stopped_can_be_tried_again() {
    let (mut rt, sent, status) = sheet(None);
    *status.lock().unwrap() = Some(stopped());
    press(&mut rt, &row_button_key("r-hook"));
    settle(&mut rt, 4);
    assert!(says(&rt).contains(FAILED), "{}", says(&rt));
    assert_eq!(sent_of(&sent, Op::CoreImportRetry).len(), 1);
    rt.frame(1.);
    press(&mut rt, &row_button_key("r-hook"));
    assert_eq!(sent_of(&sent, Op::CoreImportRetry).len(), 2);
}
