//! Deleting a session without a project: a folder of its own goes with it, a
//! folder the person picked stays.

use std::sync::Mutex;

use super::*;
use crate::rail::quick_delete::{EXPLAINS, FOLDER_TOO, SHOW_FOLDER, folder_stays};
use crate::screen_tests::sessions_rail::chat::{connected, listed};
use crate::source::quick_sessions::tests::HERE;
use crate::ui::open_failure::Action;
use alfonso_core::wire::quick_sessions::described;

const OWN: &str = "qs_own";

fn own_row(owner: &str, name: &str) -> Value {
    let mut row = row_of("open-chat", owner, name, OWN);
    described::without_project(&mut row);
    row["session"] = json!("quick-session-own");
    row
}

/// On this computer the question says that the folder is deleted, too, and
/// has a button that shows it. Pressing that button neither deletes the
/// session nor closes the question.
#[test]
fn the_question_names_the_folder_and_shows_it_without_an_answer() {
    let mut rig = connected((1280., 800.));
    let script = rig.service().script.clone();
    script.set_rows(vec![own_row(HERE, "Desk")]);
    rig.rt.update(|s, _| {
        s.windows.first_mut().quick_sessions.offered = true;
    });
    rig.ready_here();
    rig.service()
        .notice(json!({"version": 1, "changed": [OWN]}));
    rig.until("the row", |rig| rig.rows(1, HERE) == [OWN]);
    let asked: Arc<Mutex<Vec<(PathBuf, Action)>>> = Arc::default();
    let shown = asked.clone();
    rig.rt.update(move |s, _| {
        s.open_failures.test_opener = Some(Arc::new(move |path, action| {
            shown.lock().unwrap().push((path.to_owned(), action));
            Ok(())
        }));
    });
    click_row(&mut rig.rt, HERE, OWN);
    rig.until("the session's actions", |rig| {
        element(&rig.rt, MORE).is_some_and(|more| !more.disabled)
    });
    assert!(
        identity(&rig.rt).contains("No project"),
        "{}",
        identity(&rig.rt)
    );
    ask(&mut rig.rt);
    for words in [
        "Delete this session?",
        "Desk \u{b7} No project \u{b7} Chat",
        EXPLAINS,
        FOLDER_TOO,
    ] {
        assert!(drawn_text(&rig.rt, words), "{words:?} not drawn");
    }
    assert!(!drawn_text(&rig.rt, described::OWN_FOLDER));

    settle_gate(&mut rig.rt);
    click_key(&mut rig.rt, SHOW_FOLDER);
    rig.until("the folder shown", |_| !asked.lock().unwrap().is_empty());
    rig.settle();
    assert_eq!(
        *asked.lock().unwrap(),
        [(PathBuf::from(described::OWN_FOLDER), Action::OpenFolder)]
    );
    assert_eq!(stage(&rig), Some(Stage::Asking), "it answered the question");
    let deletes = rig
        .service()
        .received()
        .into_iter()
        .filter(|request| request.op == "session.delete")
        .count();
    assert_eq!(deletes, 0);
}

/// A folder on another computer can't be shown here.
#[test]
fn a_folder_on_another_computer_is_named_and_not_shown() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    a.script.set_rows(vec![own_row(A, "Studio")]);
    a.notice(&json!({"version": 1, "changed": [OWN]}));
    rig.until("the row", |rig| rig.rows(1, A).contains(&OWN.to_owned()));
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, OWN);
    rig.until("the session's actions", |rig| {
        element(&rig.rt, MORE).is_some_and(|more| !more.disabled)
    });
    ask(&mut rig.rt);
    assert!(drawn_text(&rig.rt, FOLDER_TOO));
    assert!(element(&rig.rt, SHOW_FOLDER).is_none());
}

/// A folder the person picked stays, and the question says so.
#[test]
fn a_picked_folder_stays() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    let mut row = row_of("open-chat", A, "Studio", OWN);
    described::in_picked_folder(&mut row);
    row["session"] = json!("quick-session-own");
    a.script.set_rows(vec![row]);
    a.notice(&json!({"version": 1, "changed": [OWN]}));
    rig.until("the row", |rig| rig.rows(1, A).contains(&OWN.to_owned()));
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV1);
    click_row(&mut rig.rt, A, OWN);
    rig.until("the session's actions", |rig| {
        element(&rig.rt, MORE).is_some_and(|more| !more.disabled)
    });
    ask(&mut rig.rt);
    assert!(drawn_text(&rig.rt, &folder_stays("Bread")));
    assert!(!drawn_text(&rig.rt, FOLDER_TOO));
    assert!(element(&rig.rt, SHOW_FOLDER).is_none());
}

/// For a session in a project the question says nothing of its folder.
#[test]
fn a_session_in_a_project_asks_what_it_always_asked() {
    let Chat { mut rig, .. } = showing_chat();
    ask(&mut rig.rt);
    assert!(!drawn_text(&rig.rt, FOLDER_TOO));
    assert!(element(&rig.rt, SHOW_FOLDER).is_none());
}
