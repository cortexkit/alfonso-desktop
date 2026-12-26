//! A new project whose folder the computer makes, from the Project form of
//! a workspace that is already there, with the folder jobs' calls played
//! back: what each press sends, once and through the input gate, what an
//! incomplete, unavailable or refused form never sends, and what comes of
//! an Add whose answer never came.

use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_core::panes::projects::folders::{
    name::INVALID,
    progress::{NOT_HEARD, TRY_AGAIN},
    vault::{ACCOUNTS_FAILED, CHECK_AGAIN},
};
use alfonso_core::wire::projects::{
    folder_jobs::{AddRefusal, Answer, Counts, JobState, JobStatus, Lost, Started, Unconfirmed},
    github::{Read, Transport},
};

use super::no_folder::start_with;
use super::*;
use crate::panes::projects::folders::{ADDRESS, NAME};
use crate::source::project_folders::{Event, VaultAnswer, WatchChange, recorded::Sent};

/// Where each choice stands in Start with.
pub(super) const EMPTY: usize = 1;
pub(super) const GITHUB: usize = 2;
pub(super) const PUBLIC: usize = 3;

pub(super) const ADD: &str = "projects-button-add";

/// The folder jobs' calls of `rt`, answered by `answer`.
pub(super) fn answer_folders(
    rt: &mut Runtime<App>,
    answer: impl Fn(&Sent) -> Option<Event> + Send + Sync + 'static,
) {
    rt.update(|s, _| s.data.project_folders.calls = Some(Arc::new(answer)));
}

/// Whether the control keyed `key` is drawn and can be pressed.
pub(super) fn enabled(rt: &Runtime<App>, key: &str) -> Option<bool> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key) && !element.exiting)
        .map(|element| !element.disabled)
}

pub(super) fn sent(rt: &Runtime<App>) -> Vec<Sent> {
    crate::shown::Shown::peek(&rt.state.data.project_folders)
        .sent
        .clone()
}

/// Every Add sent, with its key and parameters.
pub(super) fn adds(rt: &Runtime<App>) -> Vec<(String, Value)> {
    sent(rt)
        .into_iter()
        .filter_map(|call| match call {
            Sent::Add { key, request, .. } => Some((key, request.request().params().clone())),
            _ => None,
        })
        .collect()
}

/// The Project form of Studio, a workspace that is already there, with
/// the choice at `at` picked from Start with.
pub(super) fn form_with(rt: &mut Runtime<App>, at: usize) {
    press(rt, "projects-workspace:wk-studio");
    press(rt, "projects-button-project-add");
    until(rt, |rt| rect_of(rt, &Action::StartMenu.id()).is_some());
    start_with(rt, at);
}

/// Closes the open form, as Escape or Cancel does, from its pane.
pub(super) fn close_form(rt: &mut Runtime<App>) {
    let pane = rt
        .state
        .panes
        .projects
        .form
        .as_ref()
        .map(|form| form.pane)
        .expect("a form is open");
    // Escape in the search field only leaves the field.
    rt.update(move |_, tx| crate::ui::focus(tx, crate::holder::pane_key(pane)));
    rt.frame(0.);
    rt.update(move |s, tx| actions::activate(s, Action::CancelForm, pane, tx));
    assert!(rt.state.panes.projects.form.is_none(), "the form closed");
}

/// A job's status in `state`, as the computer reports it with no counts.
pub(super) fn status(job_id: &str, state: JobState) -> JobStatus {
    JobStatus {
        job_id: job_id.into(),
        state,
        counts: Counts::default(),
        contents: None,
    }
}

/// A computer that starts every Add as `job-1`, opens its watch, and
/// reports the job preparing.
pub(super) fn starts(call: &Sent) -> Option<Event> {
    Some(match call {
        Sent::Add { computer, key, .. } => Event::Added {
            computer: computer.clone(),
            key: key.clone(),
            answer: Answer::Reply(Started {
                job_id: "job-1".into(),
            }),
        },
        Sent::Watch { computer, number } => Event::Watch {
            computer: computer.clone(),
            number: *number,
            change: WatchChange::Opened,
        },
        Sent::Status(job) => Event::Status {
            job: job.clone(),
            answer: Answer::Reply(status(&job.job_id, JobState::Preparing)),
        },
        _ => return None,
    })
}

#[test]
fn projects_a_new_empty_folder_is_added_once_through_the_gate_and_followed() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    answer_folders(&mut rt, starts);
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    type_name(&mut rt, NAME, "notes");
    // The folder goes inside the workspace's folder, as its computer
    // spells it.
    until(&mut rt, |rt| top_of(rt, "/fixture/studio/notes").is_some());
    crate::gate::take_authorized();
    press(&mut rt, ADD);
    until(&mut rt, |rt| top_of(rt, "Creating notes").is_some());
    until(&mut rt, |rt| top_of(rt, "Preparing\u{2026}").is_some());
    let added = adds(&rt);
    assert_eq!(added.len(), 1, "one press, one Add");
    let (key, params) = &added[0];
    assert_eq!(params["workspace_id"], "wk-studio");
    assert_eq!(params["name"], "notes");
    assert_eq!(params["source"], json!({"kind": "empty"}));
    assert_eq!(params["request_key"], key.as_str());
    assert!(params.get("domain").is_none(), "no kind is sent");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "project.folder_add");
    // The watch opens before the job's first read, and nothing more is
    // read while no notice comes.
    let order: Vec<&str> = sent(&rt)
        .iter()
        .map(|call| match call {
            Sent::Add { .. } => "add",
            Sent::Watch { .. } => "watch",
            Sent::Status(_) => "status",
            _ => "other",
        })
        .collect();
    assert_eq!(order, ["add", "watch", "status"]);
    for _ in 0..120 {
        rt.frame(1. / 60.);
    }
    assert_eq!(sent(&rt).len(), 3, "an idle job reads nothing more");
    // Closing the form leaves the job running; opening it again shows it.
    close_form(&mut rt);
    until(&mut rt, |rt| top_of(rt, "Creating notes").is_none());
    press(&mut rt, "projects-button-project-add");
    until(&mut rt, |rt| top_of(rt, "Creating notes").is_some());
    assert_eq!(adds(&rt).len(), 1, "opening the form again adds nothing");
    assert!(
        sent(&rt)
            .iter()
            .all(|call| !matches!(call, Sent::Cancel(_))),
        "closing a form never cancels its job"
    );
}

#[test]
fn projects_an_incomplete_or_unavailable_new_folder_can_not_be_added() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    // The vault can't be read: the GitHub choice says so, with no rows.
    answer_folders(&mut rt, |call| match call {
        Sent::Vault(out) => Some(Event::Vault {
            ticket: out.ticket,
            answer: VaultAnswer::Accounts(Read::Transport(Transport::Failed)),
        }),
        call => starts(call),
    });
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    // No name yet.
    press(&mut rt, ADD);
    // A name the rules refuse is never changed into one they allow.
    type_name(&mut rt, NAME, " notes");
    until(&mut rt, |rt| top_of(rt, INVALID).is_some());
    press(&mut rt, ADD);
    rt.update(|_, tx| tx.focus(NAME, false));
    key(&mut rt, Key::Enter);
    // An address that isn't a public HTTPS one.
    start_with(&mut rt, PUBLIC);
    until(&mut rt, |rt| rect_of(rt, ADDRESS).is_some());
    type_name(&mut rt, ADDRESS, "https://example.org/garden.git?token=1");
    press(&mut rt, ADD);
    // GitHub with no account read: Check again stands where Add was.
    start_with(&mut rt, GITHUB);
    until(&mut rt, |rt| top_of(rt, ACCOUNTS_FAILED).is_some());
    assert!(top_of(&rt, CHECK_AGAIN).is_some());
    assert!(rect_of(&rt, ADD).is_none());
    settle(&mut rt, 10);
    assert!(adds(&rt).is_empty(), "nothing incomplete was sent");
    assert!(
        crate::gate::take_authorized()
            .iter()
            .all(|operation| operation.kind != "project.folder_add"),
        "no Add was authorized"
    );
}

#[test]
fn projects_a_folder_that_exists_holds_add_until_the_name_changes() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    answer_folders(&mut rt, |call| match call {
        Sent::Add { computer, key, .. } => Some(Event::Added {
            computer: computer.clone(),
            key: key.clone(),
            answer: Answer::Refused(AddRefusal::FolderExists),
        }),
        _ => None,
    });
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    type_name(&mut rt, NAME, "notes");
    press(&mut rt, ADD);
    until(&mut rt, |rt| {
        top_of(rt, "A folder named notes already exists.").is_some()
    });
    press(&mut rt, ADD);
    settle(&mut rt, 5);
    assert_eq!(adds(&rt).len(), 1, "the refusal holds Add");
    // A new name lets a new Add go, with a key of its own.
    type_name(&mut rt, NAME, "2");
    until(&mut rt, |rt| {
        top_of(rt, "A folder named notes already exists.").is_none()
    });
    // A second click soon after the first would read as a double click.
    pass(&mut rt, 0.6);
    press(&mut rt, ADD);
    until(&mut rt, |rt| adds(rt).len() == 2);
    let added = adds(&rt);
    assert_eq!(added[1].1["name"], "notes2");
    assert_ne!(added[0].0, added[1].0, "a resolved refusal takes a new key");
}

/// "No" to the computer's question is an answer: nothing was made, and the
/// form comes back as it was, says so, and lets another Add go.
#[test]
fn projects_an_add_nobody_confirmed_gives_the_form_back_as_it_was() {
    for (why, words) in [
        (
            Unconfirmed::Declined,
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            Unconfirmed::CannotAsk,
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
        ),
        (
            Unconfirmed::Busy,
            "Verify it\u{2019}s you is already open for something else. Answer it, then try again.",
        ),
    ] {
        let calls = Calls::default();
        let mut rt = window((1400., 1000.), &calls, |_, _| None);
        answer_folders(&mut rt, move |call| match call {
            Sent::Add { computer, key, .. } => Some(Event::Added {
                computer: computer.clone(),
                key: key.clone(),
                answer: Answer::Refused(AddRefusal::NotConfirmed(why)),
            }),
            _ => None,
        });
        form_with(&mut rt, EMPTY);
        until(&mut rt, |rt| rect_of(rt, NAME).is_some());
        type_name(&mut rt, NAME, "notes");
        press(&mut rt, ADD);
        until(&mut rt, |rt| top_of(rt, words).is_some());
        assert!(top_of(&rt, NOT_HEARD).is_none(), "the computer answered");
        assert!(rect_of(&rt, NAME).is_some());
        let form = rt.state.panes.projects.form.as_ref().unwrap();
        assert_eq!(form.new.draft.name().text(), "notes");
        settle(&mut rt, 5);
        assert_eq!(adds(&rt).len(), 1, "nothing goes again on its own");
        // A second click soon after the first would read as a double click.
        pass(&mut rt, 0.6);
        press(&mut rt, ADD);
        until(&mut rt, |rt| adds(rt).len() == 2);
        let added = adds(&rt);
        assert_eq!(added[1].1["name"], "notes");
        assert_ne!(added[0].0, added[1].0, "another Add has a key of its own");
    }
}

#[test]
fn projects_an_unanswered_add_is_kept_and_tried_again_with_its_own_key() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    let tries = Arc::new(AtomicUsize::new(0));
    let counted = tries.clone();
    answer_folders(&mut rt, move |call| match call {
        Sent::Add { computer, key, .. } if counted.fetch_add(1, Ordering::SeqCst) == 0 => {
            Some(Event::Added {
                computer: computer.clone(),
                key: key.clone(),
                answer: Answer::Lost(Lost::Unknown),
            })
        }
        call => starts(call),
    });
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    type_name(&mut rt, NAME, "notes");
    press(&mut rt, ADD);
    until(&mut rt, |rt| top_of(rt, NOT_HEARD).is_some());
    // Closing the form keeps the Add; the entry shows it again.
    close_form(&mut rt);
    until(&mut rt, |rt| top_of(rt, NOT_HEARD).is_none());
    press(&mut rt, "projects-button-project-add");
    until(&mut rt, |rt| top_of(rt, NOT_HEARD).is_some());
    assert_eq!(adds(&rt).len(), 1, "nothing is sent again on its own");
    assert!(top_of(&rt, TRY_AGAIN).is_some());
    press(&mut rt, &Action::FolderTryAgain(0).id());
    until(&mut rt, |rt| top_of(rt, "Creating notes").is_some());
    let added = adds(&rt);
    assert_eq!(added.len(), 2);
    assert_eq!(added[0], added[1], "the very same request, with its key");
    assert_eq!(tries.load(Ordering::SeqCst), 2);
}

/// The pointer goes down on `control`, stays down for `seconds` of the
/// window's clock, and comes up.
pub(super) fn hold_pointer(rt: &mut Runtime<App>, control: &str, seconds: f64) {
    let rect = rect_of(rt, control).unwrap_or_else(|| panic!("no control {control}"));
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
    rt.pointer_up(x, y);
    rt.frame(0.);
}

/// `seconds` on the window's clock, a twentieth of a second a frame.
pub(super) fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 20.).round() as usize {
        rt.frame(0.05);
    }
}

pub(super) fn cancels(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|call| matches!(call, Sent::Cancel(_)))
        .count()
}

#[test]
fn projects_cancel_clone_goes_only_when_held_to_its_end_on_a_job_still_cloning() {
    use std::sync::atomic::AtomicBool;
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    let registering = Arc::new(AtomicBool::new(false));
    let state = registering.clone();
    answer_folders(&mut rt, move |call| match call {
        Sent::Status(job) => Some(Event::Status {
            job: job.clone(),
            answer: Answer::Reply(status(
                &job.job_id,
                if state.load(Ordering::SeqCst) {
                    JobState::Registering { unsettled: false }
                } else {
                    JobState::Cloning
                },
            )),
        }),
        Sent::Cancel(job) => Some(Event::Cancelled {
            job: job.clone(),
            answer: Answer::Reply(status(&job.job_id, JobState::Cancelled)),
        }),
        call => starts(call),
    });
    form_with(&mut rt, PUBLIC);
    until(&mut rt, |rt| rect_of(rt, ADDRESS).is_some());
    type_name(&mut rt, ADDRESS, "https://example.org/studio/garden.git");
    // The address suggests the name.
    until(&mut rt, |rt| top_of(rt, "/fixture/studio/garden").is_some());
    press(&mut rt, ADD);
    until(&mut rt, |rt| top_of(rt, "Cloning garden").is_some());
    until(&mut rt, |rt| {
        rect_of(rt, "projects-button-cancel-clone").is_some()
    });
    until(&mut rt, |rt| top_of(rt, "Cloning\u{2026}").is_some());
    // Only a window in front takes a hold.
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    // Let go early: nothing is sent.
    pass(&mut rt, 0.6);
    let rect = rect_of(&rt, "projects-button-cancel-clone").unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert!(
        rt.state.windows.first().holds.is_holding(),
        "the hold started"
    );
    pass(&mut rt, 0.5);
    rt.pointer_up(x, y);
    rt.frame(0.);
    settle(&mut rt, 5);
    assert_eq!(cancels(&rt), 0, "a hold let go early sends nothing");
    // The job starts registering during a hold: nothing is sent either.
    pass(&mut rt, 0.6);
    let rect = rect_of(&rt, "projects-button-cancel-clone").unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert!(
        rt.state.windows.first().holds.is_holding(),
        "the hold started"
    );
    registering.store(true, Ordering::SeqCst);
    rt.update(|s, _| {
        s.data.project_folders.events.push(Event::Watch {
            computer: alfonso_core::panes::projects::folders::jobs::Computer {
                machine: String::new(),
                pairing: None,
            },
            number: 1,
            change: WatchChange::Notice,
        });
        s.wake_for_poll();
    });
    for _ in 0..40 {
        rt.frame(0.05);
    }
    rt.pointer_up(x, y);
    rt.frame(0.);
    until(&mut rt, |rt| {
        top_of(rt, "Registering project\u{2026}").is_some()
    });
    assert_eq!(cancels(&rt), 0, "a job registering takes no cancel");
    assert!(rect_of(&rt, "projects-button-cancel-clone").is_none());
}

#[test]
fn projects_cancel_clone_held_to_its_end_sends_one_cancel() {
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    answer_folders(&mut rt, move |call| match call {
        Sent::Status(job) => Some(Event::Status {
            job: job.clone(),
            answer: Answer::Reply(status(&job.job_id, JobState::Cloning)),
        }),
        Sent::Cancel(job) => Some(Event::Cancelled {
            job: job.clone(),
            answer: Answer::Reply(status(&job.job_id, JobState::Cancelled)),
        }),
        call => starts(call),
    });
    form_with(&mut rt, PUBLIC);
    until(&mut rt, |rt| rect_of(rt, ADDRESS).is_some());
    type_name(&mut rt, ADDRESS, "https://example.org/studio/garden.git");
    until(&mut rt, |rt| top_of(rt, "/fixture/studio/garden").is_some());
    press(&mut rt, ADD);
    until(&mut rt, |rt| {
        rect_of(rt, "projects-button-cancel-clone").is_some()
    });
    until(&mut rt, |rt| top_of(rt, "Cloning\u{2026}").is_some());
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    pass(&mut rt, 0.6);
    hold_pointer(&mut rt, "projects-button-cancel-clone", 2.);
    until(&mut rt, |rt| top_of(rt, "Clone cancelled").is_some());
    assert_eq!(cancels(&rt), 1, "one hold, one cancel");
    assert!(top_of(&rt, "No project was added.").is_some());
}

#[test]
fn projects_view_project_waits_for_the_list_to_show_the_project_the_job_added() {
    use alfonso_core::wire::projects::folder_jobs::{Added, Contents};
    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    answer_folders(&mut rt, move |call| match call {
        Sent::Status(job) => Some(Event::Status {
            job: job.clone(),
            answer: Answer::Reply(JobStatus {
                contents: Some(Contents {
                    has_submodules: true,
                    has_lfs: false,
                }),
                ..status(
                    &job.job_id,
                    JobState::Done(Added {
                        project_id: "pj-atlas".into(),
                        path: "/fixture/studio/notes".into(),
                    }),
                )
            }),
        }),
        Sent::Readback(job, read) => {
            // The first list read fails; Check again reads it once more.
            let listing = (counted.fetch_add(1, Ordering::SeqCst) > 0).then(|| {
                alfonso_core::wire::projects::listing(&bytes(&pin(SAMPLE, "list")).unwrap())
                    .unwrap()
            });
            Some(Event::Readback {
                job: job.clone(),
                read: *read,
                listing,
            })
        }
        call => starts(call),
    });
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    type_name(&mut rt, NAME, "notes");
    press(&mut rt, ADD);
    until(&mut rt, |rt| top_of(rt, "Project added").is_some());
    until(&mut rt, |rt| {
        top_of(
            rt,
            alfonso_core::panes::projects::folders::progress::LIST_NOT_UPDATED,
        )
        .is_some()
    });
    assert!(
        top_of(
            &rt,
            "The folder contains links to submodules. Use Git to download their contents."
        )
        .is_some()
    );
    assert_eq!(reads.load(Ordering::SeqCst), 1);
    press(&mut rt, &Action::JobCheckAgain(0).id());
    until(&mut rt, |rt| {
        top_of(
            rt,
            alfonso_core::panes::projects::folders::progress::LIST_NOT_UPDATED,
        )
        .is_none()
    });
    assert_eq!(
        reads.load(Ordering::SeqCst),
        2,
        "Check again reads the list once"
    );
    assert_eq!(adds(&rt).len(), 1, "nothing is added again");
    pass(&mut rt, 0.6);
    press(&mut rt, &Action::ViewProject(0).id());
    until(&mut rt, |rt| rt.state.panes.projects.form.is_none());
    assert_eq!(
        rt.state.windows.first().panes.projects.cursor,
        Some(Pick::Project("pj-atlas".into()))
    );
    // A job that ended reads nothing more.
    let calls_then = sent(&rt).len();
    for _ in 0..120 {
        rt.frame(1. / 60.);
    }
    assert_eq!(sent(&rt).len(), calls_then);
}

/// A paired shed whose Studio has the folder `/srv/studio`, sharing `ops`.
pub(super) fn shed_sharing(ops: &[Op]) -> Arc<crate::source::reach::fake::Recorder> {
    use super::computers::listing;
    let recorder = crate::source::reach::fake::Recorder::new();
    recorder.reply(
        Op::ProjectsEnumerate.name(),
        serde_json::to_vec(&listing(false, &[], &[("wk-studio", Some("/srv/studio"))])).unwrap(),
    );
    recorder.offer(ops);
    recorder
}

/// This desktop joined to a CortexKit account, as a paired computer's
/// folder jobs need.
pub(super) fn joined(s: &mut App) {
    let mut account =
        crate::source::desktop_account::Driver::for_test(alfonso_fed::RuntimeState::Joined {
            device_list_revision: 0,
            pairing: None,
        });
    account.own = Some("desk-fingerprint".into());
    s.panes.computers.account = account;
}

/// Whether each choice of the open Start with menu can be picked.
fn start_choices(rt: &mut Runtime<App>) -> Vec<bool> {
    let start = Action::StartMenu.id();
    press(rt, &start);
    until(rt, |rt| rect_of(rt, "menu-item-4").is_some());
    let enabled = (0..5)
        .map(|at| {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some(&format!("menu-item-{at}")))
                .is_some_and(|element| !element.disabled)
        })
        .collect();
    key(rt, Key::Escape);
    enabled
}

#[test]
fn projects_a_paired_computer_offers_new_folders_only_with_all_four_jobs_for_a_joined_account() {
    use super::computers::{FLEET, SHED, SHED_BOX, pairing, place};
    let base = [
        Op::ProjectsEnumerate,
        Op::ProjectRegister,
        Op::ProjectAssignWorkspace,
        Op::ProjectSetWorkspaceRoot,
        Op::CoreFolderBrowse,
    ];
    let jobs = [
        Op::ProjectFolderAdd,
        Op::ProjectFolderJob,
        Op::ProjectFolderJobsWatch,
        Op::ProjectFolderCancel,
    ];
    // Every folder-job operation with each one missing in turn, and all.
    let mut cases: Vec<(Vec<Op>, bool, bool)> = jobs
        .iter()
        .map(|missing| {
            let mut ops = base.to_vec();
            ops.extend(jobs.iter().filter(|op| *op != missing));
            (ops, true, false)
        })
        .collect();
    let all: Vec<Op> = base.iter().chain(&jobs).copied().collect();
    cases.push((all.clone(), true, true));
    // All four, while this desktop isn't joined to an account.
    cases.push((all, false, false));
    for (ops, join, offered) in cases {
        let shed = shed_sharing(&ops);
        let mut w = place(
            (1400., 1000.),
            FLEET,
            &[pairing(SHED, SHED_BOX, "Shed", &shed)],
            |_| {},
        );
        if join {
            w.rt.update(|s, _| joined(s));
        }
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
        settle(&mut w.rt, 4);
        let enabled = start_choices(&mut w.rt);
        assert_eq!(
            enabled,
            [true, offered, offered, offered, true],
            "{ops:?}, joined: {join}"
        );
        assert!(
            shed.asked()
                .iter()
                .all(|asked| !asked.method.contains("folder_add")),
            "nothing was started"
        );
    }
}

/// A vault with the GitHub accounts studio-labs, which can read files
/// unless `revoked` says it no longer can, and oak-studio, which can't,
/// and one private repository, studio-labs/garden.
pub(super) fn vault(
    revoked: Arc<std::sync::atomic::AtomicBool>,
) -> impl Fn(&Sent) -> Option<Event> + Send + Sync + 'static {
    use alfonso_core::panes::projects::folders::vault::Call;
    use alfonso_core::wire::projects::github::{AccountType, Installation, Page, Repository};
    move |call| match call {
        Sent::Vault(out) => Some(Event::Vault {
            ticket: out.ticket,
            answer: match &out.call {
                Call::Accounts => VaultAnswer::Accounts(Read::Listed(vec![
                    Installation {
                        installation_id: 7,
                        account_login: "studio-labs".into(),
                        account_type: AccountType::Organization,
                        contents_read: !revoked.load(Ordering::SeqCst),
                    },
                    Installation {
                        installation_id: 9,
                        account_login: "oak-studio".into(),
                        account_type: AccountType::User,
                        contents_read: false,
                    },
                ])),
                Call::Repositories { .. } => VaultAnswer::Repositories(Read::Listed(Page {
                    repositories: vec![Repository {
                        full_name: "studio-labs/garden".into(),
                        default_branch: "main".into(),
                        private: true,
                    }],
                    cursor: None,
                })),
            },
        }),
        call => starts(call),
    }
}

pub(super) fn vault_reads(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|call| matches!(call, Sent::Vault(_)))
        .count()
}

#[test]
fn projects_a_github_repository_is_read_again_before_its_add_goes() {
    use std::sync::atomic::AtomicBool;
    for revoke in [true, false] {
        let calls = Calls::default();
        let mut rt = window((1400., 1000.), &calls, |_, _| None);
        let revoked = Arc::new(AtomicBool::new(false));
        answer_folders(&mut rt, vault(revoked.clone()));
        form_with(&mut rt, GITHUB);
        let account = Action::AccountMenu.id();
        until(&mut rt, |rt| rect_of(rt, &account).is_some());
        assert!(top_of(&rt, "Needs permission").is_none());
        press(&mut rt, &account);
        until(&mut rt, |rt| top_of(rt, "Needs permission").is_some());
        press(&mut rt, "menu-item-0");
        let repository = Action::RepositoryMenu.id();
        until(&mut rt, |rt| rect_of(rt, &repository).is_some());
        press(&mut rt, &repository);
        until(&mut rt, |rt| top_of(rt, "Private").is_some());
        press(&mut rt, "menu-item-0");
        // The repository's name is suggested for the folder.
        until(&mut rt, |rt| top_of(rt, "/fixture/studio/garden").is_some());
        assert_eq!(vault_reads(&rt), 2, "the accounts, then one page");
        // The account loses its permission before Add.
        revoked.store(revoke, Ordering::SeqCst);
        pass(&mut rt, 0.6);
        press(&mut rt, ADD);
        until(&mut rt, |rt| vault_reads(rt) == 3);
        settle(&mut rt, 10);
        if revoke {
            assert!(
                adds(&rt).is_empty(),
                "no Add for an account that can't read"
            );
            assert!(
                top_of(
                    &rt,
                    "The GitHub App can\u{2019}t read files in studio-labs."
                )
                .is_some()
            );
        } else {
            until(&mut rt, |rt| top_of(rt, "Cloning garden").is_some());
            let added = adds(&rt);
            assert_eq!(added.len(), 1);
            assert_eq!(
                added[0].1["source"],
                json!({"kind": "github", "installation_id": 7, "repository": "studio-labs/garden"})
            );
            assert_eq!(added[0].1["name"], "garden");
        }
    }
}

#[test]
fn projects_a_workspace_with_no_folder_asks_for_one_and_sets_it_once_without_adding() {
    use std::sync::atomic::AtomicBool;
    let calls = Calls::default();
    let set = Arc::new(AtomicBool::new(false));
    let listed = set.clone();
    let mut rt = window((1400., 1000.), &calls, move |op, p| match op {
        // Studio has no folder until it is set.
        Op::ProjectsEnumerate => {
            let mut list = pin(SAMPLE, "list");
            if !listed.load(Ordering::SeqCst) {
                list["result"]["workspaces"][0]["root"] = Value::Null;
            }
            Some(list)
        }
        Op::ProjectSetWorkspaceRoot => {
            listed.store(true, Ordering::SeqCst);
            Some(set_folder(&p))
        }
        _ => None,
    });
    answer_folders(&mut rt, starts);
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    type_name(&mut rt, NAME, "notes");
    pass(&mut rt, 0.6);
    press(&mut rt, ADD);
    let choose = Action::ChooseWorkspaceRoot.id();
    until(&mut rt, |rt| {
        top_of(
            rt,
            alfonso_core::panes::projects::folders::root::NO_FOLDER_SELECTED,
        )
        .is_some()
    });
    assert!(
        top_of(
            &rt,
            alfonso_core::panes::projects::folders::root::CHOOSE_FIRST
        )
        .is_some()
    );
    assert!(calls.writes().is_empty(), "nothing is set before a choice");
    pass(&mut rt, 0.6);
    press(&mut rt, &choose);
    rt.resolve_file_dialog(Some(std::path::PathBuf::from("/fixture/studio")))
        .unwrap();
    // Read a last time, set once, read again: the form shows where the
    // folder goes, and Add isn't pressed for the person.
    until(&mut rt, |rt| top_of(rt, "/fixture/studio/notes").is_some());
    let writes = calls.writes();
    assert_eq!(writes.len(), 1, "the workspace's folder is set once");
    assert_eq!(writes[0].0, Op::ProjectSetWorkspaceRoot);
    settle(&mut rt, 10);
    assert!(adds(&rt).is_empty(), "setting the folder starts no job");
    assert!(rt.state.panes.projects.form.is_some());
}

/// As for the workspace's own Choose a folder…: once the page for a copy
/// Subconscious doesn't recognise has hidden the form, the picker opened
/// before it sets nothing.
#[test]
fn projects_a_workspace_folder_picked_for_a_form_the_page_hid_is_not_set() {
    use alfonso_core::wire::{Link, recognition::Recovery};
    for after in [false, true] {
        let calls = Calls::default();
        let mut rt = window((1400., 1000.), &calls, |op, p| match op {
            Op::ProjectsEnumerate => {
                let mut list = pin(SAMPLE, "list");
                list["result"]["workspaces"][0]["root"] = Value::Null;
                Some(list)
            }
            Op::ProjectSetWorkspaceRoot => Some(set_folder(&p)),
            _ => None,
        });
        answer_folders(&mut rt, starts);
        form_with(&mut rt, EMPTY);
        until(&mut rt, |rt| rect_of(rt, NAME).is_some());
        type_name(&mut rt, NAME, "notes");
        pass(&mut rt, 0.6);
        press(&mut rt, ADD);
        until(&mut rt, |rt| {
            rect_of(rt, &Action::ChooseWorkspaceRoot.id()).is_some()
        });
        pass(&mut rt, 0.6);
        press(&mut rt, &Action::ChooseWorkspaceRoot.id());
        let link = rt.state.data.link.clone();
        rt.update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        settle(&mut rt, 3);
        if after {
            let link = link.clone();
            rt.update(move |s, _| *s.data.link = link);
            settle(&mut rt, 3);
        }
        rt.resolve_file_dialog(Some(std::path::PathBuf::from("/fixture/studio")))
            .unwrap();
        pass(&mut rt, 0.6);
        rt.update(move |s, _| *s.data.link = link);
        pass(&mut rt, 0.6);
        assert!(calls.writes().is_empty(), "after the page: {after}");
        assert!(top_of(&rt, "notes").is_some(), "the name typed is gone");
    }
}

#[test]
fn projects_a_new_folder_whose_list_failed_reads_it_again_from_the_keyboard_before_add() {
    let calls = Calls::default();
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    // The page's list reads; the form's own read fails; the next one reads.
    let mut rt = window((1400., 1000.), &calls, move |op, _| {
        if op != Op::ProjectsEnumerate {
            return None;
        }
        (counted.fetch_add(1, Ordering::SeqCst) == 1)
            .then(|| json!({"code":"unavailable","message":"not available","detail":null}))
    });
    answer_folders(&mut rt, starts);
    form_with(&mut rt, EMPTY);
    until(&mut rt, |rt| rect_of(rt, NAME).is_some());
    type_name(&mut rt, NAME, "notes");
    let failed = "The list of projects can't be read right now.";
    until(&mut rt, |rt| top_of(rt, failed).is_some());
    let enumerated = |calls: &Calls| {
        calls
            .ops()
            .iter()
            .filter(|op| **op == Op::ProjectsEnumerate)
            .count()
    };
    let before = enumerated(&calls);
    // Add stays off, and where the folder goes isn't said.
    assert_eq!(enabled(&rt, ADD), Some(false));
    press(&mut rt, ADD);
    assert!(top_of(&rt, "/fixture/studio/notes").is_none());
    settle(&mut rt, 5);
    assert_eq!(enumerated(&calls), before, "nothing is read on its own");
    // Read again from the keyboard reads once, and keeps the name typed.
    super::keys::tab_to(&mut rt, &Action::ReadFormAgain.id());
    key(&mut rt, Key::Enter);
    until(&mut rt, |rt| top_of(rt, "/fixture/studio/notes").is_some());
    assert!(top_of(&rt, failed).is_none());
    assert_eq!(enumerated(&calls), before + 1);
    assert_eq!(enabled(&rt, ADD), Some(true));
    assert!(adds(&rt).is_empty());
    pass(&mut rt, 0.6);
    press(&mut rt, ADD);
    until(&mut rt, |rt| adds(rt).len() == 1);
    assert_eq!(adds(&rt)[0].1["name"], "notes");
}

const PLACEMENT: &str =
    include_str!("../../../../fixtures/paired-app-actions-v1/project-placement-v1.1.json");
const PLACES: &str = include_str!("../../../../fixtures/folder-browse-v1/places.json");
const PAGE: &str = include_str!("../../../../fixtures/folder-browse-v1/folder-page.json");

/// How the paired workspace folder's change goes in a test.
#[derive(Clone, Copy, Debug)]
enum RootCase {
    /// It is set, once.
    Set,
    /// The shed's list shows another folder before Use this folder….
    Changed,
    /// The paired computer changed the workspace folder before its list
    /// update reached this window.
    Unannounced,
    /// The shed stops sharing the change while it is on its way.
    Withdrawn,
    /// The last read of the shed's list fails.
    FailedRead,
    /// The form closes while the last read of the shed's list is out.
    ClosedDuringRead,
    /// The press expires while the paired computer is reading its list.
    Expired,
    /// The shed's list leaves Studio's folder out.
    MissingField,
}

/// A shed whose Studio has no folder, sharing every placement and folder
/// job operation, with its browser listing `/srv/studio` and its change
/// of Studio's folder answered as made.
fn folderless_shed() -> Arc<crate::source::reach::fake::Recorder> {
    use super::computers::listing;
    let shed = shed_sharing(&every());
    shed.replace_reply_when(
        Op::ProjectsEnumerate.name(),
        json!({}),
        &serde_json::to_vec(&listing(false, &[], &[("wk-studio", None)])).unwrap(),
    );
    let rows: Vec<Value> = serde_json::from_str(PLACEMENT).unwrap();
    let mut set = rows
        .into_iter()
        .find(|row| row["op"] == "set_workspace_root")
        .expect("a recorded change of a workspace's folder")["reply"]
        .clone();
    set["result"]["workspaceId"] = json!("wk-studio");
    set["result"]["root"] = json!("/srv/studio");
    shed.reply(
        Op::ProjectSetWorkspaceRoot.name(),
        serde_json::to_vec(&set).unwrap(),
    );
    let mut page = serde_json::from_str::<Value>(PAGE).unwrap()["reply"].clone();
    page["result"]["path"] = json!("/srv/studio");
    page["result"]["name"] = json!("studio");
    page["result"]["folders"] = json!([]);
    page["result"]["next_cursor"] = Value::Null;
    page["result"]["total"] = json!(0);
    shed.reply_when(
        Op::CoreFolderBrowse.name(),
        json!({ "path": "/srv/studio" }),
        serde_json::to_vec(&page).unwrap(),
    );
    let mut places = serde_json::from_str::<Value>(PLACES).unwrap()["reply"].clone();
    places["result"]["places"][0]["path"] = json!("/srv/studio");
    shed.reply_when(
        Op::CoreFolderBrowse.name(),
        json!({}),
        serde_json::to_vec(&places).unwrap(),
    );
    shed
}

/// Everything the shed shares: placement, browsing and the folder jobs.
pub(super) fn every() -> Vec<Op> {
    vec![
        Op::ProjectsEnumerate,
        Op::ProjectRegister,
        Op::ProjectAssignWorkspace,
        Op::ProjectSetWorkspaceRoot,
        Op::CoreFolderBrowse,
        Op::ProjectFolderAdd,
        Op::ProjectFolderJob,
        Op::ProjectFolderJobsWatch,
        Op::ProjectFolderCancel,
    ]
}

/// The shed's list, with Studio's folder `root`.
pub(super) fn shed_lists(shed: &crate::source::reach::fake::Recorder, root: &str) {
    use super::computers::listing;
    shed.replace_reply_when(
        Op::ProjectsEnumerate.name(),
        json!({}),
        &serde_json::to_vec(&listing(false, &[], &[("wk-studio", Some(root))])).unwrap(),
    );
}

#[test]
fn projects_a_paired_workspace_with_no_folder_gets_one_through_its_own_review_and_no_add() {
    use super::computers::{FLEET, SHED, SHED_BOX, drawn, enumerates, pairing, place};
    use alfonso_core::panes::projects::paired::USE_THIS;
    for case in [
        RootCase::Set,
        RootCase::Changed,
        RootCase::Withdrawn,
        RootCase::Unannounced,
        RootCase::FailedRead,
        RootCase::ClosedDuringRead,
        RootCase::Expired,
        RootCase::MissingField,
    ] {
        let shed = folderless_shed();
        let mut w = place(
            (1400., 1000.),
            FLEET,
            &[pairing(SHED, SHED_BOX, "Shed", &shed)],
            |_| {},
        );
        w.rt.update(|s, _| joined(s));
        answer_folders(&mut w.rt, starts);
        // The form opens from Studio's page, as Add a project… does there.
        w.show(Pick::Workspace("wk-studio".into()));
        w.until("Add a project…", |rt| {
            rect_of(rt, "projects-button-project-add").is_some()
        });
        press(&mut w.rt, "projects-button-project-add");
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
        let listed = enumerates(&shed);
        pass(&mut w.rt, 0.6);
        press(&mut w.rt, ADD);
        // A fresh read of the shed's list, still an explicit null, asks.
        w.until("the ask", |rt| {
            drawn(rt, "Choose a folder for Studio on Shed")
        });
        assert!(enumerates(&shed) > listed, "the list was read again first");
        let choose = Action::ChooseWorkspaceRoot.id();
        pass(&mut w.rt, 0.6);
        press(&mut w.rt, &choose);
        let first = w.rt.state.windows.first_id();
        w.until("the shed's browser", |rt| {
            super::super::browse::shown(&rt.state, first).is_some() && drawn(rt, "Home")
        });
        w.rt.update(move |s, _| {
            assert!(super::super::browse::press_row_for_test(
                s,
                first,
                "/srv/studio"
            ));
        });
        w.until("the folder listed whole", |rt| {
            super::super::browse::shown(&rt.state, first).and_then(|shown| shown.2)
                == Some("/srv/studio".to_owned())
        });
        w.rt.update(super::super::browse::choose_for_test);
        // The shed's own review of Studio's folder, under the form.
        w.until("the review", |rt| drawn(rt, USE_THIS));
        assert!(drawn(&w.rt, "/srv/studio"));
        crate::gate::take_authorized();
        match case {
            RootCase::Set => {
                // The shed lists the new folder only once the change was
                // made there.
                let made = shed.pause_reply(Op::ProjectSetWorkspaceRoot.name());
                let listed = enumerates(&shed);
                pass(&mut w.rt, 0.6);
                press(&mut w.rt, &Action::FolderReviewUse(0).id());
                w.until("the change made", |_| {
                    shed.asked().iter().any(|asked| asked.write)
                });
                assert!(
                    enumerates(&shed) > listed,
                    "the list was read afresh after the press, before the change"
                );
                assert!(!drawn(&w.rt, "/srv/studio/notes"));
                shed_lists(&shed, "/srv/studio");
                let _ = made.send(());
            }
            RootCase::Changed => {
                shed_lists(&shed, "/srv/other");
                w.rt.update(|s, _| crate::source::project_computers::refresh(s, SHED_BOX));
                w.until("the other folder", |rt| drawn(rt, "/srv/other/notes"));
                // The review went with the folder it was made on.
                assert!(rect_of(&w.rt, &Action::FolderReviewUse(0).id()).is_none());
            }
            RootCase::Unannounced => {
                shed_lists(&shed, "/srv/other");
                pass(&mut w.rt, 0.6);
                press(&mut w.rt, &Action::FolderReviewUse(0).id());
                w.idle();
                assert!(
                    shed.asked().iter().all(|request| !request.write),
                    "do not replace the folder set on the other computer"
                );
                w.until("the current folder", |rt| drawn(rt, "/srv/other/notes"));
            }
            RootCase::Withdrawn => {
                shed.hold_changes();
                pass(&mut w.rt, 0.6);
                press(&mut w.rt, &Action::FolderReviewUse(0).id());
                w.until("the change held on its way", |_| shed.changes_waiting() > 0);
                shed.offer(&[Op::ProjectsEnumerate, Op::CoreFolderBrowse]);
                shed.release_changes();
            }
            RootCase::FailedRead => {
                use alfonso_core::wire::conn::{PairedError, PairedFailure};
                shed.replace_answer(
                    Op::ProjectsEnumerate.name(),
                    json!({}),
                    Err(PairedError::Failed(PairedFailure::CannotBeReached)),
                );
                let listed = enumerates(&shed);
                pass(&mut w.rt, 0.6);
                press(&mut w.rt, &Action::FolderReviewUse(0).id());
                w.until("the last read", |_| enumerates(&shed) > listed);
            }
            RootCase::ClosedDuringRead | RootCase::Expired => {
                pass(&mut w.rt, 0.6);
                // Every read's answer waits, the last one's among them.
                shed.hold();
                let listed = enumerates(&shed);
                press(&mut w.rt, &Action::FolderReviewUse(0).id());
                w.until("the last read out", |_| enumerates(&shed) > listed);
                if matches!(case, RootCase::Expired) {
                    pass(&mut w.rt, alfonso_core::gate::EXPIRY.as_secs_f64() + 0.1);
                } else {
                    close_form(&mut w.rt);
                }
                shed.answer();
            }
            RootCase::MissingField => {
                use super::computers::listing;
                let mut list = listing(false, &[], &[("wk-studio", None)]);
                list["result"]["workspaces"][0]
                    .as_object_mut()
                    .expect("a workspace row")
                    .remove("root");
                shed.replace_reply_when(
                    Op::ProjectsEnumerate.name(),
                    json!({}),
                    &serde_json::to_vec(&list).unwrap(),
                );
                pass(&mut w.rt, 0.6);
                press(&mut w.rt, &Action::FolderReviewUse(0).id());
            }
        }
        w.until("no change out", |rt| {
            rt.state.panes.projects.paired_out.is_none()
                && rt.state.panes.projects.sending.is_none()
        });
        w.idle();
        let roots: Vec<_> = shed
            .asked()
            .into_iter()
            .filter(|asked| asked.write)
            .collect();
        let expected = match case {
            RootCase::Set => 1,
            _ => 0,
        };
        assert_eq!(roots.len(), expected, "{case:?}: writes");
        if let Some(root) = roots.first() {
            assert_eq!(root.method, Op::ProjectSetWorkspaceRoot.name());
            assert_eq!(root.params["workspaceId"], "wk-studio");
            assert_eq!(root.params["root"], "/srv/studio");
            let passed = crate::gate::take_authorized();
            assert_eq!(passed.len(), 1, "one press, for the folder alone");
            assert_eq!(passed[0].kind, Op::ProjectSetWorkspaceRoot.name());
            // The form comes back on the shed, as it was, with no Add.
            w.until("the form again", |rt| drawn(rt, "/srv/studio/notes"));
        }
        assert!(adds(&w.rt).is_empty(), "{case:?}: no project was added");
        if matches!(case, RootCase::ClosedDuringRead) {
            assert!(w.rt.state.panes.projects.form.is_none());
            continue;
        }
        let form = w.rt.state.panes.projects.form.as_ref().expect("the form");
        assert_eq!(
            form.picked().map(|picked| picked.machine.as_str()),
            Some(SHED_BOX),
            "{case:?}: still on the shed"
        );
        assert_eq!(form.new.draft.name().text(), "notes");
        if matches!(
            case,
            RootCase::Set | RootCase::Changed | RootCase::Unannounced
        ) {
            w.until("Add on", |rt| enabled(rt, ADD) == Some(true));
        }
    }
}

#[test]
fn projects_the_accounts_are_read_again_once_github_is_connected() {
    use std::sync::atomic::AtomicBool;

    let calls = Calls::default();
    let mut rt = window((1400., 1000.), &calls, |_, _| None);
    let connected = Arc::new(AtomicBool::new(false));
    let listed = vault(Arc::default());
    let now = connected.clone();
    answer_folders(&mut rt, move |call| match call {
        Sent::Vault(out) if !now.load(Ordering::SeqCst) => Some(Event::Vault {
            ticket: out.ticket,
            answer: VaultAnswer::Accounts(Read::Listed(Vec::new())),
        }),
        call => listed(call),
    });
    form_with(&mut rt, GITHUB);
    until(&mut rt, |rt| {
        top_of(rt, "No GitHub accounts connected").is_some()
    });
    assert_eq!(vault_reads(&rt), 1);
    connected.store(true, Ordering::SeqCst);
    rt.update(|s, _| crate::panes::projects::github_connected(s));
    until(&mut rt, |rt| {
        rect_of(rt, &Action::AccountMenu.id()).is_some()
    });
    assert_eq!(vault_reads(&rt), 2, "read once, with no press");
    // With the accounts there, being connected again reads nothing.
    rt.update(|s, _| crate::panes::projects::github_connected(s));
    settle(&mut rt, 4);
    assert_eq!(vault_reads(&rt), 2);
}
