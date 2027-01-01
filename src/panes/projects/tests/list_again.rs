//! When the list of projects is read once more: after a read that failed,
//! once its pause is over; over a new connection to this computer's daemon;
//! and what it leaves on the page meanwhile. So are one project's kind and
//! memory pack.

use subc_client_rs::ConnectionState;

use super::*;

mod locate_folder;

const UNREAD: &str = "The list of projects can’t be read right now.";

fn unavailable() -> Value {
    json!({"code": "unavailable", "message": "not available", "detail": null})
}

fn lists(calls: &Calls) -> usize {
    calls
        .ops()
        .iter()
        .filter(|op| **op == Op::ProjectsEnumerate)
        .count()
}

/// The Projects place in a window whose reads `reply` answers.
fn place(
    calls: &Calls,
    reply: impl FnMut(Op, Value) -> Option<Value> + Send + 'static,
) -> Runtime<App> {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| {
        setup(s, calls, reply);
        s.show_view_keyed(rules::TITLE);
    });
    settle(&mut rt, 5);
    rt
}

fn reconnect(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    settle(rt, 3);
}

/// A list that couldn't be read is read again by itself while the page is in
/// sight, and not before its pause is over.
#[test]
fn a_failed_first_read_of_the_projects_is_made_again_after_its_pause() {
    let calls = Calls::default();
    let mut failures = 1;
    let mut rt = place(&calls, move |op, _| {
        (op == Op::ProjectsEnumerate && failures > 0).then(|| {
            failures -= 1;
            unavailable()
        })
    });
    assert!(top_of(&rt, UNREAD).is_some());
    rt.frame(28.);
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), 1, "the pause was cut short");
    rt.frame(3.);
    until(&mut rt, |rt| {
        rect_of(rt, "projects-project:pj-atlas").is_some()
    });
    assert!(top_of(&rt, UNREAD).is_none());
    assert_eq!(lists(&calls), 2);
    rt.frame(700.);
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), 2, "a list that was read has no pause");
}

/// A project's kind and memory pack that couldn't be read are read again by
/// themselves after their pause, each once, while the list stays as it is.
#[test]
fn a_projects_kind_and_pack_that_failed_are_read_again_after_their_pause() {
    const KIND: &str = "@example/atlas-domain";
    let calls = Calls::default();
    let mut failing = vec![Op::ProjectContext, Op::ProjectGetPack];
    let mut rt = window((1400., 1000.), &calls, move |op, _| {
        let at = failing.iter().position(|failing| *failing == op)?;
        failing.remove(at);
        Some(unavailable())
    });
    press(&mut rt, "projects-project:pj-atlas");
    settle(&mut rt, 3);
    let count = |calls: &Calls, op: Op| calls.ops().iter().filter(|held| **held == op).count();
    let asked = |calls: &Calls| {
        (
            count(calls, Op::ProjectContext),
            count(calls, Op::ProjectGetPack),
        )
    };
    let pack = |rt: &Runtime<App>| rt.state.data.projects.facts.packs.contains_key("pj-atlas");
    assert!(top_of(&rt, KIND).is_none() && !pack(&rt));
    rt.frame(28.);
    settle(&mut rt, 3);
    assert_eq!(asked(&calls), (1, 1), "a pause was cut short");
    rt.frame(3.);
    until(&mut rt, |rt| top_of(rt, KIND).is_some() && pack(rt));
    rt.frame(700.);
    settle(&mut rt, 3);
    assert_eq!(asked(&calls), (2, 2), "what was read has no pause");
    // Opening the project checks its list once, independently of the facts.
    assert_eq!(lists(&calls), 2);
}

/// A new connection has a list that failed read at once, and one that is
/// held read again while everything the page shows of it stays.
#[test]
fn a_new_connection_has_the_projects_read_again_and_nothing_goes_meanwhile() {
    let calls = Calls::default();
    let mut failures = 1;
    let mut rt = place(&calls, move |op, _| {
        (op == Op::ProjectsEnumerate && failures > 0).then(|| {
            failures -= 1;
            unavailable()
        })
    });
    assert!(top_of(&rt, UNREAD).is_some());
    reconnect(&mut rt);
    until(&mut rt, |rt| {
        rect_of(rt, "projects-project:pj-atlas").is_some()
    });
    assert_eq!(lists(&calls), 2);

    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    press(&mut rt, "projects-project:pj-atlas");
    const KIND: &str = "@example/atlas-domain";
    until(&mut rt, |rt| top_of(rt, KIND).is_some());
    rt.update(|s, _| {
        crate::source::connection::connection_changed(
            &mut s.data,
            ConnectionState::Restored { epoch: 2 },
        );
    });
    let kinds = |calls: &Calls| {
        let ops = calls.ops();
        ops.iter().filter(|op| **op == Op::ProjectContext).count()
    };
    assert_eq!((lists(&calls), kinds(&calls)), (2, 1));
    for _ in 0..8 {
        rt.frame(1. / 60.);
        assert!(top_of(&rt, KIND).is_some(), "the project's kind went");
    }
    assert_eq!((lists(&calls), kinds(&calls)), (3, 2), "each once more");
}

/// What Entorhinal lists, which a test changes as another program would.
type Listed = Arc<Mutex<Value>>;

fn listed() -> Listed {
    Arc::new(Mutex::new(pin(SAMPLE, "list")))
}

fn answer(listed: &Listed) -> impl FnMut(Op, Value) -> Option<Value> + Send + use<> {
    let listed = listed.clone();
    move |op, _| (op == Op::ProjectsEnumerate).then(|| listed.lock().unwrap().clone())
}

const ATLAS: &str = "projects-project:pj-atlas";
const APPROVE_ATLAS: &str = "projects-button-approve:/fixture/atlas";
const CHECK_ATLAS: &str = "projects-button-check:/fixture/atlas";

fn atlas_unavailable(listed: &Listed) {
    let root = &mut listed.lock().unwrap()["result"]["projects"][0]["rootRecords"][0];
    assert_eq!(root["root"], "/fixture/atlas");
    root["identity"] = json!("unverifiable");
    root["approval"] = json!({"state":"unapproved"});
}

fn atlas_is_drawn(rt: &Runtime<App>) -> bool {
    rect_of(rt, CHECK_ATLAS).is_some()
}

#[test]
fn projects_missing_opening_the_page_checks_once_and_updates_the_card_and_row() {
    let calls = Calls::default();
    let listed = listed();
    let mut rt = window((1400., 1000.), &calls, answer(&listed));
    assert_eq!(lists(&calls), 1);
    assert!(top_of(&rt, rules::FOLDER_MISSING).is_none());
    atlas_unavailable(&listed);
    press(&mut rt, ATLAS);
    until(&mut rt, atlas_is_drawn);
    assert_eq!(lists(&calls), 2);
    assert!(rect_of(&rt, APPROVE_ATLAS).is_none());
    assert!(top_of(&rt, rules::FIND_FOLDER).is_some());
    assert!(top_of(&rt, "/fixture/atlas").is_some());
    // Both the card and the folder row say what the new list found.
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|el| { !el.exiting && el.text.as_deref() == Some(rules::FOLDER_MISSING) })
            .count(),
        2
    );
    rt.frame(8.);
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), 2, "an untouched page does not keep checking");
    assert!(calls.writes().is_empty());
}

#[test]
fn waiting_controls_projects_check_again() {
    let calls = Calls::default();
    let listed = listed();
    atlas_unavailable(&listed);
    let mut rt = window((1400., 1000.), &calls, answer(&listed));
    press(&mut rt, ATLAS);
    until(&mut rt, |rt| {
        atlas_is_drawn(rt) && rt.state.data.projects.list_pending.is_none()
    });
    let before = lists(&calls);
    let reason = "This computer can’t read the folder right now.";
    listed.lock().unwrap()["result"]["projects"][0]["rootRecords"][0]["reason"] = json!(reason);
    rt.update(|s, tx| {
        s.data.projects.delayed_refresh = Some(Vec::new());
        crate::ui::focus(tx, CHECK_ATLAS);
    });
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        CHECK_ATLAS,
        |_| lists(&calls) > before,
        |rt| {
            press(rt, CHECK_ATLAS);
            assert_eq!(lists(&calls), before + 1);
            rt.update(|s, _| {
                let held = &mut *s.data.projects;
                let replies = held.delayed_refresh.take().unwrap();
                assert_eq!(replies.len(), 1);
                held.events.extend(replies);
                s.wake_for_poll();
            })
        },
        |rt| top_of(rt, reason).is_some(),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(lists(&calls), before + 1);
    assert!(calls.writes().is_empty());
}

#[test]
fn projects_missing_check_again_reads_only_the_list_by_pointer_and_keyboard() {
    let calls = Calls::default();
    let listed = listed();
    atlas_unavailable(&listed);
    let mut rt = window((1400., 1000.), &calls, answer(&listed));
    press(&mut rt, ATLAS);
    until(&mut rt, |rt| {
        atlas_is_drawn(rt) && rt.state.data.projects.list_pending.is_none()
    });
    let mut before = calls.ops().len();
    let reason = "This computer can’t read the folder right now.";
    listed.lock().unwrap()["result"]["projects"][0]["rootRecords"][0]["reason"] = json!(reason);
    press(&mut rt, CHECK_ATLAS);
    until(&mut rt, |rt| top_of(rt, reason).is_some());
    assert_eq!(&calls.ops()[before..], &[Op::ProjectsEnumerate]);
    assert!(top_of(&rt, rules::FIND_FOLDER).is_none());

    // Tab can reach the same control and Return takes the same read path.
    press(&mut rt, ATLAS);
    let on_check = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some(CHECK_ATLAS))
    };
    for _ in 0..24 {
        if on_check(&rt) {
            break;
        }
        key(&mut rt, Key::Tab);
    }
    assert!(on_check(&rt), "Tab reaches Check again");
    before = calls.ops().len();
    *listed.lock().unwrap() = pin(SAMPLE, "list");
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| {
        rect_of(rt, CHECK_ATLAS).is_none() && top_of(rt, "Approved").is_some()
    });
    assert_eq!(&calls.ops()[before..], &[Op::ProjectsEnumerate]);
    assert!(calls.writes().is_empty());
}

#[test]
fn projects_missing_window_return_checks_once_and_a_failure_keeps_the_last_list() {
    let calls = Calls::default();
    let listed = listed();
    let mut rt = window((1400., 1000.), &calls, answer(&listed));
    rt.window_focus(true);
    settle(&mut rt, 3);
    press(&mut rt, ATLAS);
    until(&mut rt, |rt| {
        lists(&calls) >= 2 && top_of(rt, "Approved").is_some()
    });
    let before = lists(&calls);
    atlas_unavailable(&listed);
    leave_and_return(&mut rt);
    until(&mut rt, atlas_is_drawn);
    assert_eq!(lists(&calls), before + 1);

    *listed.lock().unwrap() = unavailable();
    leave_and_return(&mut rt);
    until(&mut rt, |rt| rt.state.data.projects.failed);
    assert_eq!(lists(&calls), before + 2);
    assert!(atlas_is_drawn(&rt));
    assert!(top_of(&rt, rules::FIND_FOLDER).is_some());
    assert!(top_of(&rt, UNREAD).is_none());
    assert!(calls.writes().is_empty());
}

#[test]
fn projects_missing_approval_refusal_keeps_its_words_and_checks_the_folder_again() {
    let calls = Calls::default();
    let listed = listed();
    listed.lock().unwrap()["result"]["projects"][0]["rootRecords"][0]["approval"] =
        json!({"state":"unapproved"});
    let mut list_answer = answer(&listed);
    let mut rt = window((1400., 1000.), &calls, move |op, params| {
        if op == Op::ProjectApproveRoot {
            atlas_unavailable(&listed);
            return Some(
                json!({"code":"root_not_bound", "message":"folder unavailable",
                "detail":{"reason":"folder_missing", "root":params["root"]}}),
            );
        }
        list_answer(op, params)
    });
    press(&mut rt, ATLAS);
    until(&mut rt, |rt| {
        rect_of(rt, APPROVE_ATLAS).is_some() && rt.state.data.projects.list_pending.is_none()
    });
    let before = lists(&calls);
    press(&mut rt, APPROVE_ATLAS);
    until(&mut rt, atlas_is_drawn);
    assert_eq!(lists(&calls), before + 1);
    assert_eq!(calls.writes().len(), 1);
    assert!(top_of(&rt, "The folder is missing. Nothing was approved.").is_some());
}

#[test]
fn projects_ways_out_rebinds_replaced_folders_without_approving_them() {
    let calls = Calls::default();
    let listed = listed();
    let record = |identity, epoch| {
        // Written by hand from the folder registry's enumerate serializer.
        json!({"root":"/fixture/atlas", "identity":identity,
            "registrationEpoch":epoch, "approval":{"state":"unapproved"}})
    };
    listed.lock().unwrap()["result"]["projects"][0]["rootRecords"][0] = record("replaced", "old");
    let mut list_answer = answer(&listed);
    let mut rt = window((1440., 900.), &calls, move |op, params| {
        if op == Op::ProjectRebindRoot {
            assert_eq!(params, json!({"root":"/fixture/atlas"}));
            listed.lock().unwrap()["result"]["projects"][0]["rootRecords"][0] =
                record("bound", "new");
            // Written by hand from the folder service's rebind reply.
            return Some(
                json!({"result":{"projectId":"pj-atlas", "canonicalRoot":"/fixture/atlas",
                "registrationEpoch":"new", "oldIdentity":"replaced", "identity":"bound",
                "approval":{"state":"unapproved"}, "noop":false}}),
            );
        }
        list_answer(op, params)
    });
    let use_folder = "projects-use-folder:/fixture/atlas";
    press(&mut rt, ATLAS);
    until(&mut rt, |rt| {
        rect_of(rt, use_folder).is_some() && rt.state.data.projects.list_pending.is_none()
    });
    assert!(
        top_of(
            &rt,
            "This folder was replaced or turned into a Git repository."
        )
        .is_some()
    );
    assert!(rect_of(&rt, APPROVE_ATLAS).is_none());
    press(&mut rt, use_folder);
    assert!(calls.writes().is_empty());
    assert!(top_of(&rt, super::super::rebind::QUESTION).is_some());
    crate::gate::take_authorized();
    press(&mut rt, &Action::RebindConfirm(0).id());
    until(&mut rt, |rt| rect_of(rt, APPROVE_ATLAS).is_some());
    assert_eq!(
        calls.writes().iter().map(|(op, _)| *op).collect::<Vec<_>>(),
        [Op::ProjectRebindRoot]
    );
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, Op::ProjectRebindRoot.name());
    assert_eq!(passed[0].target, "pj-atlas");
}

/// `ck workspaces assign` in a terminal: Field Notes goes into Studio.
fn assign_elsewhere(listed: &Listed) {
    let mut list = listed.lock().unwrap();
    let projects = list["result"]["projects"].as_array_mut().unwrap();
    let notes = projects
        .iter_mut()
        .find(|row| row["projectId"] == "pj-notes")
        .unwrap();
    notes["workspaceId"] = json!("wk-studio");
}

/// The person goes to another app and comes back.
fn leave_and_return(rt: &mut Runtime<App>) {
    rt.window_focus(false);
    settle(rt, 3);
    rt.window_focus(true);
    settle(rt, 3);
}

/// Another program's change shows once the person is back in the window. The
/// list is read at most once in five seconds, and one that comes back the
/// same replaces nothing.
#[test]
fn a_workspace_assigned_in_a_terminal_shows_when_the_window_is_active_again() {
    const NONE: &str = "projects-workspace:none";
    const NOTES: &str = "projects-project:pj-notes";
    let calls = Calls::default();
    let listed = listed();
    let mut rt = window((1400., 1000.), &calls, answer(&listed));
    rt.window_focus(true);
    rt.frame(6.);
    settle(&mut rt, 3);
    let before = lists(&calls);
    assert!(rect_of(&rt, NONE).is_some());

    assign_elsewhere(&listed);
    rt.frame(6.);
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), before, "at rest nothing is read");
    leave_and_return(&mut rt);
    until(&mut rt, |rt| rect_of(rt, NONE).is_none());
    assert_eq!(lists(&calls), before + 1);
    let studio = rect_of(&rt, "projects-workspace:wk-studio").expect("Studio's heading");
    let notes = rect_of(&rt, NOTES).expect("Field Notes' card");
    assert!(notes[1] > studio[1], "the card stands under Studio");

    let held = rt.state.data.projects.lists;
    leave_and_return(&mut rt);
    leave_and_return(&mut rt);
    assert_eq!(lists(&calls), before + 1, "five seconds haven't passed");
    rt.frame(5.);
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), before + 2, "once, for both returns");
    assert_eq!(rt.state.data.projects.lists, held, "the same list");
}

#[test]
fn the_list_is_not_read_again_under_an_open_form() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    rt.window_focus(true);
    rt.frame(6.);
    settle(&mut rt, 3);
    press(&mut rt, "projects-project:pj-atlas");
    press(&mut rt, &Action::More("pj-atlas".into()).id());
    press(&mut rt, "menu-item-0");
    until(&mut rt, |rt| rt.state.panes.projects.renaming.is_some());
    let before = lists(&calls);
    leave_and_return(&mut rt);
    rt.frame(6.);
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), before, "a name is being typed");
    press(&mut rt, &Action::CancelRename.id());
    until(&mut rt, |rt| rt.state.panes.projects.renaming.is_none());
    settle(&mut rt, 3);
    assert_eq!(lists(&calls), before + 1, "it goes once the field closed");
}

/// New Alfonso's workspace step lists the same workspaces. One made
/// meanwhile comes in above, and Return still picks the one the keyboard was
/// on.
#[test]
fn the_steps_of_new_fonso_read_the_list_again_and_keep_the_keyboards_row() {
    use crate::panes::commands::new_alfonso::{self, tests::step};
    use alfonso_core::panes::new_alfonso::{Space, Step};

    let calls = Calls::default();
    let listed = listed();
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| setup(s, &calls, answer(&listed)));
    rt.window_focus(true);
    settle(&mut rt, 3);
    rt.update(|s, tx| new_alfonso::begin(s, "", tx));
    until(&mut rt, |rt| top_of(rt, "Studio").is_some());
    rt.frame(6.);
    settle(&mut rt, 3);
    let before = lists(&calls);
    listed.lock().unwrap()["result"]["workspaces"]
        .as_array_mut()
        .unwrap()
        .push(json!({"workspaceId": "wk-annex", "name": "Annex", "root": null}));
    leave_and_return(&mut rt);
    until(&mut rt, |rt| top_of(rt, "Annex").is_some());
    assert_eq!(lists(&calls), before + 1);
    assert!(top_of(&rt, "Annex").unwrap() < top_of(&rt, "Studio").unwrap());
    key(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(
        step(&rt.state),
        Some(Step::Project(Space::Listed {
            id: "wk-studio".into(),
            name: "Studio".into()
        }))
    );
}
