use super::*;
use crate::source::connection::connection_changed;
use alfonso_core::app_update::Unfinished;
use subc_client_rs::ConnectionState;

#[test]
fn the_import_run_does_not_hold_reopening_but_unsaved_choices_do() {
    let running = head_running_run();
    let (mut rt, _) = window(Stage::Import, Some(running.clone()), Watch::Run(running));
    assert!(!crate::unfinished::list(&rt.state).contains(&Unfinished::Form));
    rt.update(|s, _| opened_mut(s, crate::state::FIRST).unwrap().stage = Stage::Review);
    assert!(crate::unfinished::list(&rt.state).contains(&Unfinished::Form));

    let mut rt = window_of((1440., 1000.));
    let preparing = super::super::scenes::SCENES
        .iter()
        .find(|(name, _)| *name == "import049-program-installing")
        .unwrap()
        .1;
    rt.update(move |s, _| preparing(s));
    assert!(crate::unfinished::list(&rt.state).contains(&Unfinished::Form));
}

#[test]
fn a_reconnected_import_uses_status_even_without_a_new_watch_frame() {
    let running = head_running_run();
    let (mut rt, sent) = window(Stage::Import, Some(running.clone()), Watch::Run(running));
    assert_eq!(drawn(&rt, rows::AFTER), 1);
    rt.update(|s, _| connection_changed(&mut s.data, ConnectionState::Dropped));
    settle(&mut rt, 4);
    assert_eq!(drawn(&rt, rows::AFTER), 0);
    assert_eq!(drawn(&rt, "Connection lost"), 1);

    sent.lock().unwrap().clear();
    let log = sent.clone();
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.import049).calls = Some(Arc::new(move |op, params| {
            log.lock().unwrap().push((op, params.clone()));
            if op == Op::CoreImportWatch {
                return Err(CallError::OutcomeUnknown("no watch frame".into()));
            }
            answer(op, params, &Watch::Run(head_done_run()))
        }));
        connection_changed(&mut s.data, ConnectionState::Restored { epoch: 2 });
    });
    settle(&mut rt, 4);
    assert_eq!(
        sent_of(&sent, Op::CoreImportStatus),
        [json!({"importId": recorded_import()})]
    );
    assert!(sent_of(&sent, Op::CoreImportStart).is_empty());
    assert!(sent_of(&sent, Op::CoreImportRetry).is_empty());
    assert_eq!(drawn(&rt, "Connection lost"), 0);
    assert!(
        rt.state
            .data
            .import049
            .run(&recorded_import())
            .unwrap()
            .state
            .ended()
    );
}
