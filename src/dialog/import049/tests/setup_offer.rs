use super::*;
use crate::dialog::setup::operator_prompt_scenes::{
    complete_on_open, service_ready, service_setup_required,
};

const FOOT: &str = "import049-foot-setup-operator-prompt";
const RETRY_ROW: &str = "r-hook";

pub(super) fn refusal(reason: &str) -> CallError {
    CallError::Module(
        serde_json::from_value(json!({
            "code": "operator_presence_unavailable",
            "message": "internal failure",
            "detail": {"reason": reason}
        }))
        .unwrap(),
    )
}

fn refuse(rt: &mut Runtime<App>, sent: &Sent, write: Op, reason: &'static str) {
    let log = sent.clone();
    rt.update(move |s, _| {
        service_setup_required(s);
        let held = Shown::quiet(&mut s.data.import049);
        let answer = held.calls.take().unwrap();
        held.calls = Some(Arc::new(move |op, params| {
            if op == write {
                log.lock().unwrap().push((op, params.clone()));
                return Err(refusal(reason));
            }
            answer(op, params)
        }));
    });
    settle(rt, 4);
}

pub(super) fn finish_setup(rt: &mut Runtime<App>, button: &str) {
    rt.update(|s, _| complete_on_open(s));
    press(rt, button);
    until(rt, "setup over import", |s| {
        matches!(&*s.windows.first().dialog, Some(Dialog::Setup(_)))
    });
    for _ in 0..60 {
        if rect_of(rt, "setup-close").is_some() {
            break;
        }
        rt.frame(1. / 60.);
    }
    press(rt, "setup-close");
    until(rt, "back at the import", |s| {
        opened(s, crate::state::FIRST).is_some()
    });
    assert!(rect_of(rt, button).is_some(), "not ready yet");
    rt.update(|s, _| service_ready(s));
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if rect_of(rt, button).is_none() {
            return;
        }
    }
    panic!("the setup offer stayed after the service became ready");
}

#[test]
fn setup_offer_at_import_start_preserves_the_review_and_sends_nothing_again() {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Unknown);
    refuse(&mut rt, &sent, Op::CoreImportStart, "setup_required");
    let draft = |s: &App| {
        opened(s, crate::state::FIRST)
            .unwrap()
            .setup
            .projects
            .iter()
            .flat_map(|project| &project.alfonsos)
            .map(|one| one.name.clone())
            .collect::<Vec<_>>()
    };
    let names = draft(&rt.state);
    assert!(!names.is_empty());
    press(&mut rt, IMPORT);
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    assert!(rect_of(&rt, FOOT).is_some());
    finish_setup(&mut rt, FOOT);
    assert_eq!(draft(&rt.state), names);
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    assert!(rect_of(&rt, IMPORT).is_some());
}

#[test]
fn setup_offer_is_not_shown_for_an_import_start_that_timed_out() {
    let (mut rt, sent) = window(Stage::Review, None, Watch::Unknown);
    refuse(&mut rt, &sent, Op::CoreImportStart, "timeout");
    press(&mut rt, IMPORT);
    assert_eq!(sent_of(&sent, Op::CoreImportStart).len(), 1);
    assert!(rect_of(&rt, FOOT).is_none());
    assert!(words_of(&rt, "import049-foot-note").is_some());
}

#[test]
fn setup_offer_from_retry_keeps_the_rows_replacement_and_waits_for_another_press() {
    let run = name_conflict_run();
    let (mut rt, sent) = window(Stage::Import, Some(run.clone()), Watch::Run(run));
    refuse(&mut rt, &sent, Op::CoreImportRetry, "setup_required");
    rt.update(|s, _| {
        opened_mut(s, crate::state::FIRST)
            .unwrap()
            .renames
            .insert(RETRY_ROW.into(), TextEdit::new("Replacement"));
    });
    settle(&mut rt, 4);
    press(&mut rt, &row_button_key(RETRY_ROW));
    let sends = sent_of(&sent, Op::CoreImportRetry);
    assert_eq!(sends.len(), 1);
    let setup = format!("import049-retry-{RETRY_ROW}-setup-operator-prompt");
    finish_setup(&mut rt, &setup);
    assert_eq!(sent_of(&sent, Op::CoreImportRetry), sends);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().renames[RETRY_ROW].text,
        "Replacement"
    );
}
