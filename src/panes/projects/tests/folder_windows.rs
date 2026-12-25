//! New project folders across two windows and two paired computers that go
//! by the same name, with the folder calls played back ([`Plan`]): a press
//! drawn before a change sends nothing, a working press sends once, a job
//! stays with its own computer and its own person, and the Add project
//! entry in either window brings back what the workspace has on that
//! computer.

use alfonso_core::panes::projects::folders::progress::{NOT_HEARD, TRY_AGAIN};
use alfonso_core::wire::projects::folder_jobs::{Answer, Counts, JobState, Lost};

use super::computers::{FLEET, SHED, SHED_BOX, WORKSHOP, WORKSHOP_BOX, drawn, pairing, place};
use super::folder_jobs::{
    CANCEL_CLONE, Plan, cloning, creating, hold_cancel, notice, reads, reopen, review, shows, wait,
    watches,
};
use super::folders::{
    ADD, EMPTY, adds, cancels, close_form, enabled, form_with, joined, pass, shed_lists,
    shed_sharing,
};
use super::keys::tab_to;
use super::no_folder::start_with;
use super::*;
use crate::panes::projects::folders::NAME;

/// A press on `control` as it was last drawn, with `change` made first in
/// the same frame: the press counts for what was drawn before the change.
fn press_after(rt: &mut Runtime<App>, control: &str, change: impl FnOnce(&mut App, &mut Tx)) {
    let rect = rect_of(rt, control).unwrap_or_else(|| panic!("no control {control}"));
    rt.update(change);
    click(rt, rect);
    settle(rt, 6);
}

fn folder_adds_authorized() -> usize {
    crate::gate::take_authorized()
        .iter()
        .filter(|operation| operation.kind == "project.folder_add")
        .count()
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Name,
    Destination,
    SignIn,
}

#[test]
fn projects_an_add_drawn_before_a_change_sends_nothing_and_a_fresh_one_sends_once() {
    for change in [Change::Name, Change::Destination, Change::SignIn] {
        let calls = Calls::default();
        let mut rt = window((1400., 1000.), &calls, |_, _| None);
        Plan::new().play(&mut rt);
        form_with(&mut rt, EMPTY);
        wait(&mut rt, "rect_of(rt, NAME).is_some()", |rt| {
            rect_of(rt, NAME).is_some()
        });
        type_name(&mut rt, NAME, "notes");
        wait(&mut rt, "shows(rt, \"/fixture/studio/notes\")", |rt| {
            shows(rt, "/fixture/studio/notes")
        });
        pass(&mut rt, 0.6);
        crate::gate::take_authorized();
        press_after(&mut rt, ADD, move |s, _| match change {
            Change::Name => {
                let form = s.panes.projects.form.as_mut().expect("the form");
                form.new.name = TextEdit::new("notes2");
                super::super::folders::edited(s, false);
            }
            Change::Destination => {
                // The workspace's folder, as the form's list read now gives it.
                if let Some((_, Some(listing))) = s.data.projects.form_list.as_mut() {
                    for row in listing.workspaces.iter_mut().flatten() {
                        if row.workspace_id.as_deref() == Some("wk-studio") {
                            row.root = Some(Some("/fixture/other".into()));
                        }
                    }
                }
            }
            Change::SignIn => joined(s),
        });
        assert!(
            adds(&rt).is_empty(),
            "{change:?}: a stale press sent an Add"
        );
        assert_eq!(folder_adds_authorized(), 0, "{change:?}");
        // The form as drawn now: one press, one Add.
        pass(&mut rt, 0.6);
        tab_to(&mut rt, ADD);
        key(&mut rt, Key::Enter);
        wait(&mut rt, "adds(rt).len() == 1", |rt| adds(rt).len() == 1);
        settle(&mut rt, 10);
        assert_eq!(adds(&rt).len(), 1, "{change:?}");
        assert_eq!(folder_adds_authorized(), 1, "{change:?}");
    }
}

#[test]
fn projects_a_second_add_for_the_same_workspace_and_computer_shows_the_job_there() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    Plan::new().play(&mut rt);
    creating(&mut rt);
    wait(&mut rt, "shows(rt, \"Preparing\\u{2026}\")", |rt| {
        shows(rt, "Preparing\u{2026}")
    });
    close_form(&mut rt);
    // From the pointer, then from the keyboard's entry.
    reopen(&mut rt);
    wait(&mut rt, "shows(rt, \"Creating notes\")", |rt| {
        shows(rt, "Creating notes")
    });
    assert!(rect_of(&rt, ADD).is_none(), "no second Add is offered");
    assert!(rect_of(&rt, &Action::StartMenu.id()).is_none());
    close_form(&mut rt);
    rt.update(|s, tx| {
        let pane = visible(s, s.windows.first_id()).expect("the Projects pane");
        let add = Action::AddProject {
            workspace: "wk-studio".into(),
            name: "Studio".into(),
        };
        actions::activate(s, add, pane, tx);
    });
    wait(&mut rt, "shows(rt, \"Creating notes\")", |rt| {
        shows(rt, "Creating notes")
    });
    settle(&mut rt, 10);
    assert_eq!(adds(&rt).len(), 1);
}

/// Opens the form of Studio in the first window, as Add a project… does,
/// and picks the paired computer `machine` once both of the same name can
/// be picked.
fn form_on(w: &mut super::computers::Window, machine: &str) {
    w.rt.update(|s, tx| {
        let pane = visible(s, s.windows.first_id()).expect("the Projects pane");
        let add = Action::AddProject {
            workspace: "wk-studio".into(),
            name: "Studio".into(),
        };
        actions::activate(s, add, pane, tx);
    });
    w.until("the form", |rt| rect_of(rt, "projects-form").is_some());
    w.until("both computers pickable", |rt| {
        super::super::paired::choice_words(&rt.state)
            .iter()
            .filter(|(words, on)| words.starts_with("Workshop") && *on)
            .count()
            == 2
    });
    let machine = machine.to_owned();
    w.rt.update(move |s, tx| super::super::paired::pick_for_test(s, Some(&machine), tx));
}

#[test]
fn projects_two_computers_of_one_name_and_two_windows_keep_each_add_with_its_computer() {
    let workshop = shed_sharing(&super::folders::every());
    shed_lists(&workshop, r"D:\Work\studio");
    let shed = shed_sharing(&super::folders::every());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[
            pairing(WORKSHOP, WORKSHOP_BOX, "Workshop", &workshop),
            pairing(SHED, SHED_BOX, "Workshop", &shed),
        ],
        |_| {},
    );
    w.rt.update(|s, _| joined(s));
    let plan = Plan::new();
    // The shed's Add is lost; every later one starts a job.
    plan.adds
        .lock()
        .unwrap()
        .push(Some(Answer::Lost(Lost::Unknown)));
    plan.play(&mut w.rt);
    form_on(&mut w, SHED_BOX);
    w.until("the shed's list", |rt| {
        rt.state.data.project_computers.current(SHED_BOX).is_some()
    });
    start_with(&mut w.rt, EMPTY);
    w.until("the name field", |rt| rect_of(rt, NAME).is_some());
    type_name(&mut w.rt, NAME, "notes");
    w.until("the shed's folder", |rt| drawn(rt, "/srv/studio/notes"));
    // Picked over to the other Workshop in the press's own frame: the
    // press was drawn for the shed, and counts for nothing.
    pass(&mut w.rt, 0.6);
    crate::gate::take_authorized();
    press_after(&mut w.rt, ADD, |s, tx| {
        super::super::paired::pick_for_test(s, Some(WORKSHOP_BOX), tx)
    });
    assert!(
        adds(&w.rt).is_empty(),
        "a press drawn for the other computer"
    );
    assert_eq!(folder_adds_authorized(), 0);
    w.rt.update(|s, tx| super::super::paired::pick_for_test(s, Some(SHED_BOX), tx));
    w.until("the shed's folder again", |rt| {
        drawn(rt, "/srv/studio/notes")
    });
    pass(&mut w.rt, 0.6);
    press(&mut w.rt, ADD);
    w.until("the lost Add", |rt| shows(rt, NOT_HEARD));
    let first = super::folder_jobs::last_add(&w.rt);
    assert_eq!(first.0.machine, SHED_BOX);
    assert_eq!(first.0.pairing.as_deref(), Some(SHED));
    // The form closes after the Add went: nothing is cancelled or sent.
    close_form(&mut w.rt);
    w.idle();
    assert_eq!(adds(&w.rt).len(), 1);
    assert_eq!(cancels(&w.rt), 0);

    // A second window on the same place.
    crate::windows::let_tests_open_windows();
    w.rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut w.rt, 2);
    let b = w.rt.shared_window_keys()[0].to_owned();
    w.rt.with_window(&b, |window| {
        window.update(|s, tx| s.open_view_keyed(rules::TITLE, tx));
        settle(window, 3);
        // The new window's input gate settles as the first one's did, on
        // its own clock, which its last frame left as the gate's.
        window.update(|s, tx| {
            let now = crate::gate::now(s);
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
        });
        press(window, "projects-workspace:wk-studio");
        press(window, "projects-button-project-add");
        // Add a project… there opens the form on the shed, where the Add
        // whose answer never came is.
        wait(window, "shows(rt, NOT_HEARD)", |rt| shows(rt, NOT_HEARD));
        assert!(shows(window, TRY_AGAIN));
    })
    .expect("the second window is open");
    assert_eq!(adds(&w.rt).len(), 1, "opening it again sends nothing");
    let b_id =
        w.rt.state
            .windows
            .ids()
            .last()
            .copied()
            .expect("two windows");
    assert_eq!(
        w.rt.state
            .panes
            .projects
            .form
            .as_ref()
            .map(|form| form.window),
        Some(b_id)
    );
    // The other computer of the same name has nothing held: a new folder
    // there starts its own job.
    w.rt.with_window(&b, |window| {
        window.update(|s, tx| super::super::paired::pick_for_test(s, Some(WORKSHOP_BOX), tx));
        wait(window, "!shows(rt, NOT_HEARD)", |rt| !shows(rt, NOT_HEARD));
        start_with(window, EMPTY);
        wait(window, "rect_of(rt, NAME).is_some()", |rt| {
            rect_of(rt, NAME).is_some()
        });
        type_name(window, NAME, "notes");
    })
    .expect("the second window is open");
    w.rt.with_window(&b, |window| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !shows(window, r"D:\Work\studio\notes") {
            window.frame(0.);
            std::thread::sleep(Duration::from_millis(5));
            assert!(Instant::now() < deadline, "never saw the workshop's folder");
        }
        pass(window, 0.6);
        press(window, ADD);
        wait(window, "shows(rt, \"Creating notes\")", |rt| {
            shows(rt, "Creating notes")
        });
    })
    .expect("the second window is open");
    let second = super::folder_jobs::last_add(&w.rt);
    assert_eq!(second.0.machine, WORKSHOP_BOX);
    assert_ne!(second.1, first.1, "a new request takes a new key");
    // Back on the shed, its Add is still unanswered; Try again from the
    // keyboard sends that very request once.
    w.rt.with_window(&b, |window| {
        window.update(|s, tx| super::super::paired::pick_for_test(s, Some(SHED_BOX), tx));
        wait(window, "shows(rt, NOT_HEARD)", |rt| shows(rt, NOT_HEARD));
        crate::gate::take_authorized();
        let try_again = Action::FolderTryAgain(review(window)).id();
        tab_to(window, &try_again);
        key(window, Key::Enter);
        wait(window, "adds(rt).len() == 3", |rt| adds(rt).len() == 3);
    })
    .expect("the second window is open");
    let added = adds(&w.rt);
    assert_eq!(added[2], added[0], "the same key and parameters");
    let again = super::folder_jobs::last_add(&w.rt);
    assert_eq!(again.0, first.0, "the same computer and pairing");
    assert_eq!(folder_adds_authorized(), 1);
}

#[test]
fn projects_a_job_parked_for_another_person_is_not_read_cancelled_or_opened_until_it_returns() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    rt.update(|s, _| joined(s));
    let plan = Plan::new();
    plan.state(JobState::Cloning, Counts::default());
    plan.play(&mut rt);
    cloning(&mut rt);
    wait(&mut rt, "enabled(rt, CANCEL_CLONE) == Some(true)", |rt| {
        enabled(rt, CANCEL_CLONE) == Some(true)
    });
    let job_review = review(&rt);
    // A hold begun, and another person signed in before its end.
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    pass(&mut rt, 0.6);
    let [x, y, width, height] = rect_of(&rt, CANCEL_CLONE).expect("Cancel clone");
    let (x, y) = (x + width / 2., y + height / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert!(rt.state.windows.first().holds.is_holding());
    rt.update(|s, _| s.panes.computers.account.own = Some("other-desk".into()));
    pass(&mut rt, 2.);
    rt.pointer_up(x, y);
    settle(&mut rt, 6);
    assert_eq!(cancels(&rt), 0, "a hold across a change of person");
    // The job is parked: hidden, and neither read nor followed.
    wait(&mut rt, "!shows(rt, \"Cloning garden\")", |rt| {
        !shows(rt, "Cloning garden")
    });
    let (read, watched) = (reads(&rt), watches(&rt));
    notice(&mut rt);
    for _ in 0..60 {
        rt.frame(1. / 60.);
    }
    assert_eq!(reads(&rt), read, "nothing is read for another person");
    // Presses drawn for the job before the change do nothing.
    let cursor = rt.state.windows.first().panes.projects.cursor.clone();
    for action in [
        Action::JobCheckAgain(job_review),
        Action::ViewProject(job_review),
        Action::BackToForm(job_review),
        Action::FolderTryAgain(job_review),
    ] {
        rt.update(move |s, tx| {
            let pane = visible(s, s.windows.first_id()).expect("the Projects pane");
            actions::activate(s, action, pane, tx);
        });
        settle(&mut rt, 3);
    }
    assert_eq!(rt.state.windows.first().panes.projects.cursor, cursor);
    assert_eq!((reads(&rt), cancels(&rt), adds(&rt).len()), (read, 0, 1));
    // The other person can't start a second job on that workspace and
    // computer while the first one runs.
    if enabled(&rt, ADD) == Some(true) {
        pass(&mut rt, 0.6);
        press(&mut rt, ADD);
        settle(&mut rt, 6);
    }
    assert_eq!(adds(&rt).len(), 1);
    // The same person, verified again: the job shows, its watch opens again
    // and it is read again.
    rt.update(|s, _| s.panes.computers.account.own = Some("desk-fingerprint".into()));
    wait(&mut rt, "shows(rt, \"Cloning garden\")", |rt| {
        shows(rt, "Cloning garden")
    });
    wait(&mut rt, "watches(rt) > watched && reads(rt) > read", |rt| {
        watches(rt) > watched && reads(rt) > read
    });
    wait(&mut rt, "enabled(rt, CANCEL_CLONE) == Some(true)", |rt| {
        enabled(rt, CANCEL_CLONE) == Some(true)
    });
    plan.cancel(Some(Answer::Reply(super::folders::status(
        super::folder_jobs::JOB,
        JobState::Cancelled,
    ))));
    hold_cancel(&mut rt);
    wait(&mut rt, "shows(rt, \"Clone cancelled\")", |rt| {
        shows(rt, "Clone cancelled")
    });
    assert_eq!(cancels(&rt), 1);
}

#[test]
fn projects_an_add_drawn_before_its_paired_link_was_replaced_sends_nothing() {
    use super::computers::pair;
    let shed = shed_sharing(&super::folders::every());
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(SHED, SHED_BOX, "Shed", &shed)],
        |_| {},
    );
    w.rt.update(|s, _| joined(s));
    Plan::new().play(&mut w.rt);
    w.rt.update(|s, tx| {
        let pane = visible(s, s.windows.first_id()).expect("the Projects pane");
        let add = Action::AddProject {
            workspace: "wk-studio".into(),
            name: "Studio".into(),
        };
        actions::activate(s, add, pane, tx);
    });
    w.until("the form", |rt| rect_of(rt, "projects-form").is_some());
    w.until("the shed pickable", |rt| {
        super::super::paired::choice_words(&rt.state)
            .iter()
            .any(|(words, on)| words == "Shed" && *on)
    });
    w.rt.update(|s, tx| super::super::paired::pick_for_test(s, Some(SHED_BOX), tx));
    w.until("the shed's list", |rt| {
        rt.state.data.project_computers.current(SHED_BOX).is_some()
    });
    start_with(&mut w.rt, EMPTY);
    w.until("the name field", |rt| rect_of(rt, NAME).is_some());
    type_name(&mut w.rt, NAME, "notes");
    w.until("the shed's folder", |rt| drawn(rt, "/srv/studio/notes"));
    let link = |rt: &Runtime<App>| {
        rt.state
            .data
            .computer_bindings
            .get(SHED)
            .map(|binding| binding.number)
    };
    let first = link(&w.rt).expect("the shed's link");
    pass(&mut w.rt, 0.6);
    crate::gate::take_authorized();
    // The shed comes back over another link in the press's own frame: the
    // press was drawn for the first link, and counts for nothing.
    let again = shed_sharing(&super::folders::every());
    press_after(&mut w.rt, ADD, |s, _| {
        pair(s, &[pairing(SHED, SHED_BOX, "Shed", &again)])
    });
    w.idle();
    assert!(
        adds(&w.rt).is_empty(),
        "a press drawn over the replaced link"
    );
    assert_eq!(folder_adds_authorized(), 0);
    // Drawn again over the new link, one press sends one Add, authorized
    // for that link.
    w.until("the new link", |rt| {
        link(rt).is_some_and(|now| now != first)
    });
    if w.rt
        .state
        .panes
        .projects
        .form
        .as_ref()
        .and_then(|form| form.picked())
        .is_none_or(|picked| picked.machine != SHED_BOX)
    {
        w.rt.update(|s, tx| super::super::paired::pick_for_test(s, Some(SHED_BOX), tx));
    }
    w.until("Add over the new link", |rt| enabled(rt, ADD) == Some(true));
    let second = link(&w.rt).expect("the new link");
    pass(&mut w.rt, 0.6);
    press(&mut w.rt, ADD);
    w.until("the Add", |rt| adds(rt).len() == 1);
    w.idle();
    assert_eq!(adds(&w.rt).len(), 1);
    let passed: Vec<_> = crate::gate::take_authorized()
        .into_iter()
        .filter(|operation| operation.kind == "project.folder_add")
        .collect();
    assert_eq!(passed.len(), 1);
    assert!(
        passed[0].target.contains(&format!("number: {second}")),
        "authorized for the new link: {}",
        passed[0].target
    );
    assert!(shed.asked().iter().all(|asked| !asked.write));
}
