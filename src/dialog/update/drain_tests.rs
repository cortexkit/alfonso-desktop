use super::*;

use crate::dialog::update::drain::{CONFIRM, row_key, scenes::waiting};

const ROW: &str = "Waiting for 3 runs to finish their current steps";
const QUESTION: &str = "Restart Model Runner now?";
const WAIT_OVER: &str =
    r#"{"type":"waiting_over","schema":"ck.setup.event/v1","seq":8,"module_id":"model-runner"}"#;
const PART_DONE: &str = r#"{"type":"part","schema":"ck.setup.event/v1","seq":8,"component":"model-runner","state":"done","text":"updated"}"#;
const RUN_END: &str = r#"{"type":"end","schema":"ck.setup.event/v1","seq":8,"exit_code":0}"#;

fn row(rt: &Runtime<App>) -> Option<alfonso_core::panes::update::drain::Key> {
    Shown::peek(&rt.state.data.update)
        .waiting
        .first()?
        .key
        .clone()
}

fn sent(rt: &Runtime<App>) -> &[String] {
    &rt.state.update_run.script.as_ref().unwrap().drained
}

fn question(rt: &mut Runtime<App>) -> String {
    let control = row_key(&row(rt).expect("the waiting row has a button"));
    tap(rt, &control);
    assert!(shows(rt, QUESTION));
    assert!(sent(rt).is_empty());
    control
}

#[test]
fn update_drain_escape_restores_the_row_and_updates_page_has_only_show() {
    let mut rt = with(|s| waiting(s, true, true));
    assert!(shows(&rt, ROW));
    let key = question(&mut rt);
    assert!(shows(&rt, "3 runs are in the middle of a step."));
    assert!(shows(&rt, "writing a reply"));
    assert!(shows(&rt, "running a tool"));
    assert!(shows(&rt, "for 40 seconds") || shows(&rt, "for 41 seconds"));
    assert!(shows(&rt, "in 7 minutes at the latest"));
    assert!(shows(&rt, "Keep waiting"));
    press(&mut rt, Key::Escape);
    assert!(!shows(&rt, QUESTION));
    assert!(shows(&rt, ROW));
    assert_eq!(keyboard_at(&rt), Some(key));
    press(&mut rt, Key::Escape);
    assert!(shows(
        &rt,
        "Model Runner waits for 3 runs to finish their current steps"
    ));
    assert!(show_row(&rt).is_some());
    assert!(!shows(&rt, "Restart now…"));
}

#[test]
fn update_drain_closes_the_question_when_the_wait_ends() {
    for ending in [Some(WAIT_OVER), Some(PART_DONE), Some(RUN_END), None] {
        let mut rt = with(|s| waiting(s, true, true));
        question(&mut rt);
        rt.update(move |s, _| {
            if let Some(ending) = ending {
                s.update_run.play(ending, 0, 1, None);
            } else {
                s.data.health.connection_changed(ConnectionState::Dropped);
            }
        });
        settle(&mut rt, 4);
        assert!(open_here(&rt), "the update stays open: {ending:?}");
        assert!(!shows(&rt, QUESTION), "{ending:?}");
        assert!(sent(&rt).is_empty());
        assert_eq!(keyboard_at(&rt).as_deref(), Some(SURFACE), "{ending:?}");
    }
}

#[test]
fn update_drain_needs_a_fresh_report_and_an_advertised_operation() {
    let mut rt = with(|s| waiting(s, true, false));
    assert!(shows(&rt, ROW));
    assert!(row(&rt).is_none());
    assert!(!shows(&rt, "Restart now…"));
    rt.update(|s, _| crate::source::update::describe_drain(&mut s.data, true));
    settle(&mut rt, 3);
    let button = row_key(&row(&rt).unwrap());
    assert!(rect_of(&rt, &button).is_some());
    rt.frame(31.);
    settle(&mut rt, 3);
    assert!(shows(
        &rt,
        "Waiting for running work to finish its current step"
    ));
    assert!(rect_of(&rt, &button).is_none());
    assert!(sent(&rt).is_empty());
}

#[test]
fn update_drain_no_list_has_no_frame() {
    let mut rt = with(|s| waiting(s, false, true));
    assert!(shows(
        &rt,
        "Waiting for running work to finish its current step"
    ));
    question(&mut rt);
    assert!(shows(&rt, "Running work is in the middle of a step."));
    assert!(rect_of(&rt, "update-drain-list").is_none());
}

#[test]
fn update_drain_hides_a_wait_that_ends_in_the_same_replay_batch() {
    let rt = with(|s| {
        waiting(s, true, true);
        s.update_run.play(WAIT_OVER, 0, 1, None);
    });
    assert!(open_here(&rt));
    assert!(!shows(&rt, ROW));
    assert!(!shows(&rt, "Restart now…"));
    assert!(row(&rt).is_none());
}

#[test]
fn update_drain_one_gated_press_targets_only_the_waiting_part() {
    let mut rt = with(|s| waiting(s, true, true));
    rt.update(|s, _| {
        s.update_run
            .script
            .as_mut()
            .unwrap()
            .drain_answers
            .as_mut()
            .unwrap()
            .push_back(Ok(false))
    });
    question(&mut rt);
    tap(&mut rt, CONFIRM);
    assert!(sent(&rt).is_empty(), "the look-only window did not send");
    admit(&mut rt);
    tap(&mut rt, CONFIRM);
    assert_eq!(sent(&rt), ["model-runner"]);
    assert_eq!(
        authorized(),
        [(
            "supervisor.drain_now",
            "model-runner".into(),
            "21:20261222T160000Z-4f9a:7:0:model-runner".into()
        )]
    );
    assert!(shows(&rt, "Restarting…"));
    assert!(!shows(&rt, "That didn’t work."), "ended false is quiet");
    tap(&mut rt, CONFIRM);
    assert_eq!(sent(&rt), ["model-runner"]);
    assert!(authorized().is_empty());
    rt.update(|s, _| s.update_run.play(WAIT_OVER, 0, 1, None));
    settle(&mut rt, 4);
    assert!(!shows(&rt, QUESTION));
}

#[test]
fn update_drain_failure_rearms_only_for_another_press() {
    let mut rt = with(|s| waiting(s, true, true));
    rt.update(|s, _| {
        s.update_run
            .script
            .as_mut()
            .unwrap()
            .drain_answers
            .as_mut()
            .unwrap()
            .extend([Err("refused".into()), Ok(true)])
    });
    question(&mut rt);
    admit(&mut rt);
    tap(&mut rt, CONFIRM);
    assert!(shows(&rt, "That didn’t work. The update goes on waiting."));
    assert!(shows(&rt, "Restart now"));
    rt.frame(5.);
    assert_eq!(sent(&rt), ["model-runner"]);
    tap(&mut rt, CONFIRM);
    assert_eq!(sent(&rt), ["model-runner", "model-runner"]);
    assert!(!shows(&rt, "That didn’t work."));
    assert!(shows(&rt, "Restarting…"));
}

#[test]
fn update_drain_two_windows_show_one_wait_but_open_only_one_question() {
    let (mut rt, other) = two_windows();
    rt.update(|s, _| waiting(s, true, true));
    in_window(&mut rt, &other, open);
    settle(&mut rt, 4);
    let key = row(&rt).unwrap();
    let opened = |s: &App| {
        s.windows
            .ids()
            .into_iter()
            .filter(|&which| super::super::opened(s, which).is_some())
            .count()
    };
    assert_eq!(opened(&rt.state), 2);
    let first = key.clone();
    rt.update(move |s, tx| drain::open(s, &first, tx));
    in_window(&mut rt, &other, move |s, tx| drain::open(s, &key, tx));
    assert_eq!(
        opened(&rt.state),
        1,
        "only the window under the question is covered"
    );
    assert!(matches!(
        Shown::peek(&rt.state.windows.get(crate::state::FIRST).dialog),
        Some(Dialog::RestartPart(_))
    ));
    assert!(sent(&rt).is_empty());
}

#[test]
fn update_drain_does_not_change_setups_list() {
    let mut rt = with(|s| waiting(s, true, true));
    assert!(shows(&rt, ROW));
    press(&mut rt, Key::Escape);
    assert!(!open_here(&rt));
    rt.update(|s, _| crate::dialog::setup::scenes::show(s, "setup-progress"));
    settle(&mut rt, 4);
    assert!(row(&rt).is_some(), "the shared update is still waiting");
    assert!(shows(&rt, "Waiting to install"));
    assert!(!shows(&rt, ROW));
    assert!(!shows(&rt, "Restart now…"));
}
