//! A new project folder's job in the window, with every folder call played
//! back by a fake that answers as a test plans it ([`Plan`]): what an Add
//! with no answer, a lost one, a late one and a refusal nobody knows leave
//! on the screen, what each status read and each cancel's answer shows, and
//! that nothing is sent again on its own, by press or by clock.

use std::sync::{Arc, Mutex};

use alfonso_core::panes::projects::folders::{
    jobs::{Computer, JobRef},
    progress::{self, NOT_HEARD, TRY_AGAIN},
};
use alfonso_core::wire::projects::{
    Listing,
    folder_jobs::{
        AddRefusal, Added, Answer, CancelRefusal, Contents, Counts, JobState, JobStatus, Lost,
        Started,
    },
};

use super::folders::{
    ADD, EMPTY, GITHUB, PUBLIC, adds, answer_folders, cancels, close_form, enabled, form_with,
    hold_pointer, pass, sent, status,
};
use super::keys::{focused, tab_to};
use super::*;
use crate::panes::projects::folders::{ADDRESS, NAME};
use crate::shown::Shown;
use crate::source::project_folders::{Event, WatchChange, recorded::Sent};

pub(super) const JOB: &str = "job-1";
pub(super) const CANCEL_CLONE: &str = "projects-button-cancel-clone";
pub(super) const GARDEN_URL: &str = "https://example.org/studio/garden.git";

type Shared<T> = Arc<Mutex<T>>;
type VaultFn = Arc<dyn Fn(&Sent) -> Option<Event> + Send + Sync>;

/// How the fake computer answers each folder call, changed as a test goes.
/// `None` in a slot means the call gets no answer until the test delivers
/// one.
#[derive(Clone)]
pub(super) struct Plan {
    /// The answers to each Add in turn; once these run out, every Add
    /// starts `JOB`.
    pub(super) adds: Shared<Vec<Option<Answer<Started, AddRefusal>>>>,
    pub(super) watch: Shared<Option<WatchChange>>,
    pub(super) status: Shared<Option<Answer<JobStatus, String>>>,
    pub(super) cancel: Shared<Option<Answer<JobStatus, CancelRefusal>>>,
    /// What each list read after a job done finds; `None` when it fails.
    pub(super) listing: Shared<Option<Listing>>,
    /// The vault's answers, for a GitHub repository.
    pub(super) vault: Option<VaultFn>,
}

impl Plan {
    pub(super) fn new() -> Self {
        Self {
            adds: Arc::default(),
            watch: Arc::new(Mutex::new(Some(WatchChange::Opened))),
            status: Arc::new(Mutex::new(Some(Answer::Reply(status(
                JOB,
                JobState::Preparing,
            ))))),
            cancel: Arc::default(),
            listing: Arc::default(),
            vault: None,
        }
    }

    /// With the vault of studio-labs and its private garden repository.
    pub(super) fn with_vault(mut self) -> Self {
        let revoked = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.vault = Some(Arc::new(super::folders::vault(revoked)));
        self
    }

    pub(super) fn status(&self, answer: Option<Answer<JobStatus, String>>) {
        *self.status.lock().unwrap() = answer;
    }

    /// Every status read says `state`, with `counts`.
    pub(super) fn state(&self, state: JobState, counts: Counts) {
        self.status(Some(Answer::Reply(JobStatus {
            counts,
            ..status(JOB, state)
        })));
    }

    pub(super) fn cancel(&self, answer: Option<Answer<JobStatus, CancelRefusal>>) {
        *self.cancel.lock().unwrap() = answer;
    }

    pub(super) fn watch(&self, change: Option<WatchChange>) {
        *self.watch.lock().unwrap() = change;
    }

    pub(super) fn listing(&self, listing: Option<Listing>) {
        *self.listing.lock().unwrap() = listing;
    }

    /// The fake's answer to `call`.
    fn answer(&self, call: &Sent) -> Option<Event> {
        match call {
            Sent::Add { computer, key, .. } => {
                let answer = {
                    let mut adds = self.adds.lock().unwrap();
                    if adds.is_empty() {
                        Some(Answer::Reply(Started { job_id: JOB.into() }))
                    } else {
                        adds.remove(0)
                    }
                };
                answer.map(|answer| Event::Added {
                    computer: computer.clone(),
                    key: key.clone(),
                    answer,
                })
            }
            Sent::Watch { computer, number } => {
                (*self.watch.lock().unwrap()).map(|change| Event::Watch {
                    computer: computer.clone(),
                    number: *number,
                    change,
                })
            }
            Sent::Status(job) => self
                .status
                .lock()
                .unwrap()
                .clone()
                .map(|answer| Event::Status {
                    job: job.clone(),
                    answer,
                }),
            Sent::Cancel(job) => {
                self.cancel
                    .lock()
                    .unwrap()
                    .clone()
                    .map(|answer| Event::Cancelled {
                        job: job.clone(),
                        answer,
                    })
            }
            Sent::Readback(job, read) => Some(Event::Readback {
                job: job.clone(),
                read: *read,
                listing: self.listing.lock().unwrap().clone(),
            }),
            Sent::Vault(_) => self.vault.as_ref().and_then(|vault| vault(call)),
        }
    }

    /// Plays the folder calls of `rt` back with this plan.
    pub(super) fn play(&self, rt: &mut Runtime<App>) {
        let plan = self.clone();
        answer_folders(rt, move |call| plan.answer(call));
    }
}

/// This computer, as a job names it.
pub(super) fn here() -> Computer {
    Computer {
        machine: String::new(),
        pairing: None,
    }
}

/// Hands `event` to the window's next poll, as an answer arriving late.
pub(super) fn deliver(rt: &mut Runtime<App>, event: Event) {
    rt.update(move |s, _| {
        Shown::quiet(&mut s.data.project_folders).events.push(event);
        s.wake_for_poll();
    });
    rt.frame(0.);
}

pub(super) fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

pub(super) fn reads(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|call| matches!(call, Sent::Status(_)))
        .count()
}

pub(super) fn watches(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|call| matches!(call, Sent::Watch { .. }))
        .count()
}

pub(super) fn readbacks(rt: &Runtime<App>) -> usize {
    sent(rt)
        .iter()
        .filter(|call| matches!(call, Sent::Readback(..)))
        .count()
}

/// The computer and key of the last Add sent.
pub(super) fn last_add(rt: &Runtime<App>) -> (Computer, String) {
    sent(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Sent::Add { computer, key, .. } => Some((computer, key)),
            _ => None,
        })
        .expect("an Add went")
}

/// The job the last cancel named.
pub(super) fn last_cancel(rt: &Runtime<App>) -> JobRef {
    sent(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Sent::Cancel(job) => Some(job),
            _ => None,
        })
        .expect("a cancel went")
}

/// A notice on the last watch opened: each of its jobs is read again.
pub(super) fn notice(rt: &mut Runtime<App>) {
    let (computer, number) = sent(rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Sent::Watch { computer, number } => Some((computer, number)),
            _ => None,
        })
        .expect("a watch was opened");
    deliver(
        rt,
        Event::Watch {
            computer,
            number,
            change: WatchChange::Notice,
        },
    );
}

/// The open form's review number, which its presses are drawn for.
pub(super) fn review(rt: &Runtime<App>) -> u64 {
    rt.state
        .panes
        .projects
        .form
        .as_ref()
        .expect("a form is open")
        .review
}

/// A new empty folder named notes, added.
pub(super) fn creating(rt: &mut Runtime<App>) {
    form_with(rt, EMPTY);
    wait(rt, "rect_of(rt, NAME).is_some()", |rt| {
        rect_of(rt, NAME).is_some()
    });
    type_name(rt, NAME, "notes");
    wait(
        rt,
        "top_of(rt, \"/fixture/studio/notes\").is_some()",
        |rt| top_of(rt, "/fixture/studio/notes").is_some(),
    );
    pass(rt, 0.6);
    press(rt, ADD);
    wait(rt, "top_of(rt, \"Creating notes\").is_some()", |rt| {
        top_of(rt, "Creating notes").is_some()
    });
}

/// A clone of the public garden address, added.
pub(super) fn cloning(rt: &mut Runtime<App>) {
    form_with(rt, PUBLIC);
    wait(rt, "rect_of(rt, ADDRESS).is_some()", |rt| {
        rect_of(rt, ADDRESS).is_some()
    });
    type_name(rt, ADDRESS, GARDEN_URL);
    wait(
        rt,
        "top_of(rt, \"/fixture/studio/garden\").is_some()",
        |rt| top_of(rt, "/fixture/studio/garden").is_some(),
    );
    pass(rt, 0.6);
    press(rt, ADD);
    wait(rt, "top_of(rt, \"Cloning garden\").is_some()", |rt| {
        top_of(rt, "Cloning garden").is_some()
    });
}

/// studio-labs/garden from the vault, added.
pub(super) fn github_clone(rt: &mut Runtime<App>) {
    form_with(rt, GITHUB);
    let account = Action::AccountMenu.id();
    wait(rt, "rect_of(rt, &account).is_some()", |rt| {
        rect_of(rt, &account).is_some()
    });
    press(rt, &account);
    wait(rt, "top_of(rt, \"Needs permission\").is_some()", |rt| {
        top_of(rt, "Needs permission").is_some()
    });
    press(rt, "menu-item-0");
    let repository = Action::RepositoryMenu.id();
    wait(rt, "rect_of(rt, &repository).is_some()", |rt| {
        rect_of(rt, &repository).is_some()
    });
    press(rt, &repository);
    wait(rt, "top_of(rt, \"Private\").is_some()", |rt| {
        top_of(rt, "Private").is_some()
    });
    press(rt, "menu-item-0");
    wait(
        rt,
        "top_of(rt, \"/fixture/studio/garden\").is_some()",
        |rt| top_of(rt, "/fixture/studio/garden").is_some(),
    );
    pass(rt, 0.6);
    press(rt, ADD);
    wait(rt, "top_of(rt, \"Cloning garden\").is_some()", |rt| {
        top_of(rt, "Cloning garden").is_some()
    });
}

/// Cancel clone held by the pointer to the end of its hold.
pub(super) fn hold_cancel(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().window_active = true);
    pass(rt, 0.6);
    hold_pointer(rt, CANCEL_CLONE, 2.);
}

fn new_window() -> Runtime<App> {
    let calls = Calls::default();
    window((1400., 1000.), &calls, |_, _| None)
}

/// Draws frames until `ready` holds, for at most five seconds, giving a
/// paired computer's threads a moment between frames; fails naming `what`.
pub(super) fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        rt.frame(1. / 60.);
        if ready(rt) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "never saw {what}; the form draws {:?}",
            form_texts(rt)
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Every text the open form draws, for a failure's message.
pub(super) fn form_texts(rt: &Runtime<App>) -> Vec<String> {
    let Some([x, y, w, h]) = rect_of(rt, "projects-detail") else {
        return Vec::new();
    };
    rt.elements()
        .into_iter()
        .filter(|element| {
            let [ex, ey, ..] = element.rect;
            !element.exiting && ex >= x && ey >= y && ex <= x + w && ey <= y + h
        })
        .filter_map(|element| element.text)
        .collect()
}

/// The workspace's Add a project button, pressed once it shows again
/// after the form closed.
pub(super) fn reopen(rt: &mut Runtime<App>) {
    let add = "projects-button-project-add";
    wait(rt, add, |rt| rect_of(rt, add).is_some());
    pass(rt, 0.6);
    press(rt, add);
}

#[test]
fn projects_an_add_not_answered_yet_is_not_a_lost_one_and_its_late_start_shows_the_job() {
    let mut rt = new_window();
    let plan = Plan::new();
    plan.adds.lock().unwrap().push(None);
    plan.play(&mut rt);
    creating(&mut rt);
    settle(&mut rt, 20);
    assert!(!shows(&rt, NOT_HEARD), "no answer yet is not a lost one");
    assert!(!shows(&rt, TRY_AGAIN));
    let (computer, key) = last_add(&rt);
    assert_eq!(computer, here());
    deliver(
        &mut rt,
        Event::Added {
            computer,
            key,
            answer: Answer::Reply(Started { job_id: JOB.into() }),
        },
    );
    wait(&mut rt, "shows(rt, \"Preparing\\u{2026}\")", |rt| {
        shows(rt, "Preparing\u{2026}")
    });
    assert!(!shows(&rt, NOT_HEARD));
    assert_eq!(adds(&rt).len(), 1);
}

#[test]
fn projects_a_lost_add_says_so_and_its_late_start_stands_over_any_later_answer() {
    let mut rt = new_window();
    let plan = Plan::new();
    // The first Add is lost; Try again gets no answer for now.
    plan.adds
        .lock()
        .unwrap()
        .extend([Some(Answer::Lost(Lost::Unknown)), None]);
    plan.play(&mut rt);
    creating(&mut rt);
    wait(&mut rt, "shows(rt, NOT_HEARD)", |rt| shows(rt, NOT_HEARD));
    assert!(shows(&rt, TRY_AGAIN));
    settle(&mut rt, 30);
    assert_eq!(adds(&rt).len(), 1, "nothing is sent again on its own");
    // Try again from the keyboard: the very same request, once.
    crate::gate::take_authorized();
    let try_again = Action::FolderTryAgain(review(&rt)).id();
    tab_to(&mut rt, &try_again);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "adds(rt).len() == 2", |rt| adds(rt).len() == 2);
    let added = adds(&rt);
    assert_eq!(added[0], added[1], "the same key and parameters");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "project.folder_add");
    let (computer, key) = last_add(&rt);
    assert_eq!(computer, here(), "the same computer");
    settle(&mut rt, 3);
    assert_eq!(
        enabled(&rt, &Action::FolderTryAgain(review(&rt)).id()),
        Some(false)
    );
    // The first Add's start arrives late: the job shows.
    deliver(
        &mut rt,
        Event::Added {
            computer: computer.clone(),
            key: key.clone(),
            answer: Answer::Reply(Started { job_id: JOB.into() }),
        },
    );
    wait(&mut rt, "shows(rt, \"Preparing\\u{2026}\")", |rt| {
        shows(rt, "Preparing\u{2026}")
    });
    // Try again's own answer, lost, comes after: the start stands.
    deliver(
        &mut rt,
        Event::Added {
            computer,
            key,
            answer: Answer::Lost(Lost::Unknown),
        },
    );
    settle(&mut rt, 10);
    assert!(shows(&rt, "Preparing\u{2026}"));
    assert!(!shows(&rt, NOT_HEARD));
    assert_eq!(adds(&rt).len(), 2);
}

#[test]
fn projects_an_unknown_refusal_after_an_add_stays_unanswered_and_starts_nothing_more() {
    let mut rt = new_window();
    let plan = Plan::new();
    plan.adds
        .lock()
        .unwrap()
        .push(Some(Answer::Refused(AddRefusal::Other("disk_full".into()))));
    plan.play(&mut rt);
    creating(&mut rt);
    wait(&mut rt, "shows(rt, NOT_HEARD)", |rt| shows(rt, NOT_HEARD));
    assert!(shows(&rt, TRY_AGAIN));
    assert!(rect_of(&rt, NAME).is_none(), "the form doesn't come back");
    settle(&mut rt, 30);
    assert_eq!(adds(&rt).len(), 1);
    assert_eq!(reads(&rt), 0);
    // Opening the form again shows the same Add, unanswered.
    close_form(&mut rt);
    reopen(&mut rt);
    wait(&mut rt, "shows(rt, NOT_HEARD)", |rt| shows(rt, NOT_HEARD));
    assert_eq!(adds(&rt).len(), 1);
}

#[test]
fn projects_a_refused_watch_and_a_failed_read_keep_the_progress_and_recover_by_the_clock() {
    let mut rt = new_window();
    let plan = Plan::new();
    plan.watch(Some(WatchChange::Ended { clean: false }));
    plan.state(
        JobState::Cloning,
        Counts {
            received_bytes: Some(4096),
            objects: Some(600),
            total_objects: Some(1000),
        },
    );
    plan.play(&mut rt);
    cloning(&mut rt);
    wait(&mut rt, "600 of 1,000", |rt| shows(rt, "600 of 1,000"));
    // The watch couldn't be opened: the job is read once all the same.
    assert_eq!((watches(&rt), reads(&rt)), (1, 1));
    // The watch is opened again a second later, on the window's clock, and
    // refused again: a watch that never opened owes no read.
    wait(&mut rt, "the second watch", |rt| watches(rt) == 2);
    assert_eq!(reads(&rt), 1, "no read beyond the one owed");
    // The next one opens, two seconds after that: the job is read, and the
    // read fails.
    plan.watch(Some(WatchChange::Opened));
    plan.status(Some(Answer::Unreadable));
    wait(&mut rt, "the third watch", |rt| watches(rt) == 3);
    wait(&mut rt, "the failed read", |rt| {
        shows(rt, progress::PROGRESS_FAILED)
    });
    assert_eq!(reads(&rt), 2);
    assert!(shows(&rt, "600 of 1,000"), "the progress shown stays");
    assert!(shows(&rt, progress::RECEIVING));
    // That read goes again on its own after its wait, with no notice, and
    // finds the job done. Nothing is added or cancelled again.
    plan.state(
        JobState::Done(Added {
            project_id: "pj-garden".into(),
            path: "/fixture/studio/garden".into(),
        }),
        Counts::default(),
    );
    wait(&mut rt, "the job done", |rt| shows(rt, progress::DONE));
    assert_eq!(reads(&rt), 3);
    assert!(!shows(&rt, progress::PROGRESS_FAILED));
    assert_eq!(adds(&rt).len(), 1);
    assert_eq!(cancels(&rt), 0);
}

/// A clone running, with its status read and Cancel clone ready.
fn clone_running(plan: &Plan) -> Runtime<App> {
    let mut rt = new_window();
    plan.state(JobState::Cloning, Counts::default());
    plan.play(&mut rt);
    cloning(&mut rt);
    wait(&mut rt, "shows(rt, \"Cloning\\u{2026}\")", |rt| {
        shows(rt, "Cloning\u{2026}")
    });
    wait(&mut rt, "enabled(rt, CANCEL_CLONE) == Some(true)", |rt| {
        enabled(rt, CANCEL_CLONE) == Some(true)
    });
    rt
}

#[test]
fn projects_a_pending_cancel_waits_for_the_jobs_own_end() {
    let plan = Plan::new();
    let mut rt = clone_running(&plan);
    hold_cancel(&mut rt);
    assert_eq!(cancels(&rt), 1, "one hold, one cancel");
    wait(&mut rt, "shows(rt, progress::WAITING_FOR_CANCEL)", |rt| {
        shows(rt, progress::WAITING_FOR_CANCEL)
    });
    assert_eq!(enabled(&rt, CANCEL_CLONE), Some(false));
    // A second hold while it waits sends nothing.
    hold_pointer(&mut rt, CANCEL_CLONE, 2.);
    assert_eq!(cancels(&rt), 1);
    let job = last_cancel(&rt);
    deliver(
        &mut rt,
        Event::Cancelled {
            job,
            answer: Answer::Reply(status(JOB, JobState::Cancelled)),
        },
    );
    wait(&mut rt, "shows(rt, \"Clone cancelled\")", |rt| {
        shows(rt, "Clone cancelled")
    });
    assert_eq!(cancels(&rt), 1);
}

#[test]
fn projects_a_lost_cancel_is_only_checked_again_and_cancel_works_anew_once_confirmed() {
    let plan = Plan::new();
    let mut rt = clone_running(&plan);
    // The status read after the loss waits, so the notice can be seen.
    plan.cancel(Some(Answer::Lost(Lost::Unknown)));
    plan.status(None);
    let before = reads(&rt);
    hold_cancel(&mut rt);
    assert_eq!(cancels(&rt), 1);
    wait(&mut rt, "shows(rt, progress::CANCEL_UNCONFIRMED)", |rt| {
        shows(rt, progress::CANCEL_UNCONFIRMED)
    });
    // The job is read after the loss; no cancel goes again on its own.
    wait(&mut rt, "reads(rt) == before + 1", |rt| {
        reads(rt) == before + 1
    });
    for _ in 0..120 {
        rt.frame(1. / 60.);
    }
    assert_eq!(cancels(&rt), 1, "no cancel is sent on its own");
    assert_eq!(enabled(&rt, CANCEL_CLONE), Some(false));
    // That read's answer comes: the job still clones, so Cancel works.
    let job = sent(&rt)
        .into_iter()
        .rev()
        .find_map(|call| match call {
            Sent::Status(job) => Some(job),
            _ => None,
        })
        .expect("the job was read");
    deliver(
        &mut rt,
        Event::Status {
            job,
            answer: Answer::Reply(status(JOB, JobState::Cloning)),
        },
    );
    wait(&mut rt, "enabled(rt, CANCEL_CLONE) == Some(true)", |rt| {
        enabled(rt, CANCEL_CLONE) == Some(true)
    });
    // Check again from the keyboard reads the status once, and cancels
    // nothing.
    plan.state(JobState::Cloning, Counts::default());
    let check = Action::JobCheckAgain(review(&rt)).id();
    let read = reads(&rt);
    tab_to(&mut rt, &check);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "reads(rt) == read + 1", |rt| reads(rt) == read + 1);
    settle(&mut rt, 10);
    assert_eq!(reads(&rt), read + 1);
    assert_eq!(cancels(&rt), 1);
    // The existing hold works anew, once.
    plan.cancel(Some(Answer::Reply(status(JOB, JobState::Cancelled))));
    hold_cancel(&mut rt);
    wait(&mut rt, "shows(rt, \"Clone cancelled\")", |rt| {
        shows(rt, "Clone cancelled")
    });
    assert_eq!(cancels(&rt), 2);
}

#[test]
fn projects_a_cancel_that_meets_the_end_shows_the_jobs_actual_end() {
    let plan = Plan::new();
    let mut rt = clone_running(&plan);
    plan.cancel(Some(Answer::Reply(status(
        JOB,
        JobState::Done(Added {
            project_id: "pj-garden".into(),
            path: "/fixture/studio/garden".into(),
        }),
    ))));
    hold_cancel(&mut rt);
    wait(&mut rt, "shows(rt, progress::DONE)", |rt| {
        shows(rt, progress::DONE)
    });
    assert!(!shows(&rt, "Clone cancelled"), "a late end is not a cancel");
    assert_eq!(cancels(&rt), 1);
}

#[test]
fn projects_a_cancel_refused_as_not_cancellable_reads_the_job_again() {
    let plan = Plan::new();
    let mut rt = clone_running(&plan);
    plan.cancel(Some(Answer::Refused(CancelRefusal::NotCancellable)));
    plan.state(JobState::Registering { unsettled: true }, Counts::default());
    let before = reads(&rt);
    hold_cancel(&mut rt);
    wait(
        &mut rt,
        "shows(rt, \"Registering project\\u{2026}\")",
        |rt| shows(rt, "Registering project\u{2026}"),
    );
    assert_eq!(reads(&rt), before + 1, "the job is read again, once");
    assert!(shows(&rt, progress::UNSETTLED));
    assert!(
        rect_of(&rt, CANCEL_CLONE).is_none(),
        "registering takes no cancel"
    );
    assert_eq!(cancels(&rt), 1);
}

/// How a new folder's job is started, its title, and the label and value
/// of what it is made from.
type Source = (
    fn(&mut Runtime<App>),
    &'static str,
    &'static str,
    &'static str,
);

/// Each source of a new folder.
fn sources() -> [Source; 3] {
    [
        (creating, "Creating notes", "Name", "notes"),
        (cloning, "Cloning garden", "Repository", GARDEN_URL),
        (
            github_clone,
            "Cloning garden",
            "Repository",
            "studio-labs/garden",
        ),
    ]
}

fn counts(objects: Option<u64>, total: Option<u64>) -> Counts {
    Counts {
        received_bytes: Some(2048),
        objects,
        total_objects: total,
    }
}

#[test]
fn projects_each_source_titles_its_job_and_its_state_alone_names_the_phase() {
    for (start, title, label, from) in sources() {
        let mut rt = new_window();
        let plan = Plan::new().with_vault();
        plan.play(&mut rt);
        start(&mut rt);
        wait(&mut rt, "shows(rt, \"Preparing\\u{2026}\")", |rt| {
            shows(rt, "Preparing\u{2026}")
        });
        assert!(shows(&rt, title), "{title}");
        assert!(
            shows(&rt, label) && shows(&rt, from),
            "{title}: {label} {from}"
        );
        // While the job runs and no notice comes, nothing more is read.
        let read = reads(&rt);
        for _ in 0..120 {
            rt.frame(1. / 60.);
        }
        assert_eq!(reads(&rt), read, "{title}: a read with no notice");
        // Each state, with and without both counts making sense: the bar
        // and its count show only for a clone receiving objects.
        let cases: [(JobState, Counts, &str, Option<&str>); 8] = [
            (
                JobState::Preparing,
                counts(None, None),
                "Preparing\u{2026}",
                None,
            ),
            (
                JobState::Cloning,
                counts(Some(600), Some(1000)),
                "Cloning\u{2026}",
                Some("600 of 1,000"),
            ),
            (
                JobState::Cloning,
                counts(None, None),
                "Cloning\u{2026}",
                None,
            ),
            (
                JobState::Cloning,
                counts(Some(600), None),
                "Cloning\u{2026}",
                None,
            ),
            (
                JobState::Cloning,
                counts(Some(1200), Some(1000)),
                "Cloning\u{2026}",
                None,
            ),
            (
                JobState::Cloning,
                counts(Some(0), Some(0)),
                "Cloning\u{2026}",
                None,
            ),
            (
                JobState::CheckingOut,
                counts(Some(1000), Some(1000)),
                "Checking out files\u{2026}",
                None,
            ),
            (
                JobState::Registering { unsettled: false },
                counts(None, None),
                "Registering project\u{2026}",
                None,
            ),
        ];
        for (state, counted, phase, received) in cases {
            plan.state(state.clone(), counted);
            let read = reads(&rt);
            notice(&mut rt);
            wait(&mut rt, "reads(rt) == read + 1", |rt| reads(rt) == read + 1);
            settle(&mut rt, 3);
            let at = format!("{title}, {state:?} with {counted:?}");
            // With no count that makes sense the phase words show; with one, the receiving
            // count shows.
            assert_eq!(shows(&rt, phase), received.is_none(), "{at}: {phase}");
            assert!(shows(&rt, title), "{at}: the title stays");
            assert_eq!(shows(&rt, progress::RECEIVING), received.is_some(), "{at}");
            if let Some(received) = received {
                assert!(shows(&rt, received), "{at}: {received}");
            }
            assert!(!shows(&rt, progress::UNSETTLED), "{at}");
        }
        plan.state(JobState::Registering { unsettled: true }, Counts::default());
        notice(&mut rt);
        wait(&mut rt, "shows(rt, progress::UNSETTLED)", |rt| {
            shows(rt, progress::UNSETTLED)
        });
        assert!(rect_of(&rt, CANCEL_CLONE).is_none());
        assert!(
            !shows(&rt, progress::DONE),
            "registering is never a success"
        );
        assert_eq!(adds(&rt).len(), 1);
    }
}

/// The list read after `project` was added to Studio's `workspace` at
/// `path`, with its name `name`.
pub(super) fn listed(project: &str, name: &str, path: &str, workspace: &str) -> Listing {
    let mut reply = super::computers::listing(
        false,
        &[(project, name, path)],
        &[("wk-studio", Some("/fixture/studio"))],
    );
    reply["result"]["projects"][0]["workspaceId"] = json!(workspace);
    alfonso_core::wire::projects::listing(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

/// Done, with notes added to Studio's workspace.
fn done() -> JobState {
    JobState::Done(Added {
        project_id: "pj-notes".into(),
        path: "/fixture/studio/notes".into(),
    })
}

#[test]
fn projects_done_says_only_what_its_folder_holds_and_turns_still_once_found() {
    const SUBMODULES: &str =
        "The folder contains links to submodules. Use Git to download their contents.";
    const LFS: &str =
        "The folder contains pointers to large files. Use Git to download their contents.";
    const BOTH: &str = "The folder contains links to submodules and pointers to large files. Use Git to download their contents.";
    let flags = |submodules, lfs| {
        Some(Contents {
            has_submodules: submodules,
            has_lfs: lfs,
        })
    };
    for (contents, said) in [
        (None, None),
        (flags(false, false), None),
        (flags(true, false), Some(SUBMODULES)),
        (flags(false, true), Some(LFS)),
        (flags(true, true), Some(BOTH)),
    ] {
        let mut rt = new_window();
        let plan = Plan::new();
        plan.status(Some(Answer::Reply(JobStatus {
            contents,
            ..status(JOB, done())
        })));
        plan.listing(Some(listed(
            "pj-notes",
            "notes",
            "/fixture/studio/notes",
            "wk-studio",
        )));
        plan.play(&mut rt);
        creating(&mut rt);
        wait(&mut rt, "shows(rt, progress::DONE)", |rt| {
            shows(rt, progress::DONE)
        });
        wait(
            &mut rt,
            "{ enabled(rt, &Action::ViewProject(review(rt)).id()) == Some(true) }",
            |rt| enabled(rt, &Action::ViewProject(review(rt)).id()) == Some(true),
        );
        for words in [SUBMODULES, LFS, BOTH] {
            assert_eq!(
                shows(&rt, words),
                said == Some(words),
                "{contents:?}: {words}"
            );
        }
        assert_eq!(
            shows(&rt, "Some files weren\u{2019}t downloaded"),
            said.is_some(),
            "{contents:?}"
        );
        // A job that ended reads, sends and draws nothing more.
        let calls = sent(&rt).len();
        for _ in 0..120 {
            rt.frame(1. / 60.);
        }
        assert_eq!(sent(&rt).len(), calls, "{contents:?}: idle frames sent");
        assert_eq!(readbacks(&rt), 1);
        crate::screen_tests::quiet_motion(&mut rt);
        settle(&mut rt, 4);
        assert_eq!(rt.wake_deadline(), None, "{contents:?}: a wake is due");
        assert!(!rt.frame(1. / 60.), "{contents:?}: a frame is due at rest");
    }
}

#[test]
fn projects_cancelled_says_so_for_each_source_and_goes_back_to_the_form_as_it_was() {
    for (start, title, _, _) in sources() {
        let mut rt = new_window();
        let plan = Plan::new().with_vault();
        plan.state(JobState::Cancelled, Counts::default());
        plan.play(&mut rt);
        start(&mut rt);
        let clones = title.starts_with("Cloning");
        let ended = if clones {
            "Clone cancelled"
        } else {
            "Creation cancelled"
        };
        wait(&mut rt, "shows(rt, ended)", |rt| shows(rt, ended));
        assert!(shows(&rt, "No project was added."), "{title}");
        let label = super::super::folders::computer_label(
            &rt.state,
            rt.state.panes.projects.form.as_ref().expect("the form"),
        );
        assert_eq!(
            shows(&rt, &format!("The clone stopped on {label}.")),
            clones,
            "{title}"
        );
        // Back to form, from the keyboard: the form as it was, with the
        // keyboard on Start with.
        let back = Action::BackToForm(review(&rt)).id();
        tab_to(&mut rt, &back);
        key(&mut rt, Key::Enter);
        wait(&mut rt, "rect_of(rt, NAME).is_some()", |rt| {
            rect_of(rt, NAME).is_some()
        });
        settle(&mut rt, 2);
        assert_eq!(focused(&rt), Some(Action::StartMenu.id()), "{title}");
        assert_eq!(adds(&rt).len(), 1, "{title}");
    }
}

#[test]
fn projects_view_project_takes_only_the_project_of_the_jobs_id_in_its_workspace() {
    for (case, listing) in [
        (
            "a row of the same name and folder with another id",
            Some(listed(
                "pj-other",
                "notes",
                "/fixture/studio/notes",
                "wk-studio",
            )),
        ),
        (
            "the project's id in another workspace",
            Some(listed(
                "pj-notes",
                "notes",
                "/fixture/studio/notes",
                "wk-other",
            )),
        ),
        ("a list read that failed", None),
    ] {
        let mut rt = new_window();
        let plan = Plan::new();
        plan.state(done(), Counts::default());
        plan.listing(listing);
        plan.play(&mut rt);
        creating(&mut rt);
        wait(&mut rt, "shows(rt, progress::LIST_NOT_UPDATED)", |rt| {
            shows(rt, progress::LIST_NOT_UPDATED)
        });
        let view = Action::ViewProject(review(&rt)).id();
        assert_eq!(enabled(&rt, &view), Some(false), "{case}");
        assert_eq!(readbacks(&rt), 1, "{case}");
        // A press on View project before the list shows it opens nothing.
        let cursor = rt.state.windows.first().panes.projects.cursor.clone();
        press(&mut rt, &view);
        settle(&mut rt, 4);
        assert!(rt.state.panes.projects.form.is_some(), "{case}");
        assert_eq!(rt.state.windows.first().panes.projects.cursor, cursor);
        settle(&mut rt, 30);
        assert_eq!(readbacks(&rt), 1, "{case}: no list read on its own");
        // Check again reads the list once; it shows the project now.
        plan.listing(Some(listed(
            "pj-notes",
            "notes",
            "/fixture/studio/notes",
            "wk-studio",
        )));
        let check = Action::JobCheckAgain(review(&rt)).id();
        tab_to(&mut rt, &check);
        key(&mut rt, Key::Enter);
        wait(&mut rt, "enabled(rt, &view) == Some(true)", |rt| {
            enabled(rt, &view) == Some(true)
        });
        assert_eq!(readbacks(&rt), 2, "{case}");
        assert!(!shows(&rt, progress::LIST_NOT_UPDATED));
        assert_eq!(adds(&rt).len(), 1, "{case}: nothing is added again");
        pass(&mut rt, 0.6);
        press(&mut rt, &view);
        wait(&mut rt, "rt.state.panes.projects.form.is_none()", |rt| {
            rt.state.panes.projects.form.is_none()
        });
        assert_eq!(
            rt.state.windows.first().panes.projects.cursor,
            Some(Pick::Project("pj-notes".into())),
            "{case}"
        );
    }
}

#[test]
fn projects_closing_a_form_before_its_add_goes_sends_nothing() {
    // Named and closed before Add.
    let mut rt = new_window();
    let plan = Plan::new();
    plan.play(&mut rt);
    form_with(&mut rt, EMPTY);
    wait(&mut rt, "rect_of(rt, NAME).is_some()", |rt| {
        rect_of(rt, NAME).is_some()
    });
    type_name(&mut rt, NAME, "notes");
    crate::gate::take_authorized();
    close_form(&mut rt);
    settle(&mut rt, 10);
    assert!(adds(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    // A GitHub repository's Add waits for the accounts to be read again:
    // the form closes before that read answers, and its late answer starts
    // nothing.
    let mut rt = new_window();
    let held: Shared<Option<Option<Event>>> = Arc::default();
    let mut plan = Plan::new().with_vault();
    let answers = plan.vault.clone().expect("the vault");
    let rechecks = held.clone();
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    plan.vault = Some(Arc::new(move |call: &Sent| {
        // The accounts, a page, then the read again after Add, held.
        if reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 2 {
            *rechecks.lock().unwrap() = Some(answers(call));
            return None;
        }
        answers(call)
    }));
    plan.play(&mut rt);
    form_with(&mut rt, GITHUB);
    let account = Action::AccountMenu.id();
    wait(&mut rt, "rect_of(rt, &account).is_some()", |rt| {
        rect_of(rt, &account).is_some()
    });
    press(&mut rt, &account);
    wait(
        &mut rt,
        "top_of(rt, \"Needs permission\").is_some()",
        |rt| top_of(rt, "Needs permission").is_some(),
    );
    press(&mut rt, "menu-item-0");
    let repository = Action::RepositoryMenu.id();
    wait(&mut rt, "rect_of(rt, &repository).is_some()", |rt| {
        rect_of(rt, &repository).is_some()
    });
    press(&mut rt, &repository);
    wait(&mut rt, "top_of(rt, \"Private\").is_some()", |rt| {
        top_of(rt, "Private").is_some()
    });
    press(&mut rt, "menu-item-0");
    wait(
        &mut rt,
        "top_of(rt, \"/fixture/studio/garden\").is_some()",
        |rt| top_of(rt, "/fixture/studio/garden").is_some(),
    );
    pass(&mut rt, 0.6);
    press(&mut rt, ADD);
    wait(&mut rt, "held.lock().unwrap().is_some()", |_| {
        held.lock().unwrap().is_some()
    });
    close_form(&mut rt);
    let answer = held
        .lock()
        .unwrap()
        .take()
        .flatten()
        .expect("the vault answers the read again");
    deliver(&mut rt, answer);
    settle(&mut rt, 10);
    assert!(
        adds(&rt).is_empty(),
        "a form closed before its Add went sends none"
    );
}

#[test]
fn projects_a_github_account_without_file_access_explains_why_by_mouse_and_keyboard() {
    for keyboard in [false, true] {
        let mut rt = new_window();
        Plan::new().with_vault().play(&mut rt);
        form_with(&mut rt, GITHUB);
        let account = Action::AccountMenu.id();
        wait(&mut rt, "accounts ready", |rt| {
            enabled(rt, &account) == Some(true)
        });
        tab_to(&mut rt, &account);
        key(&mut rt, Key::Enter);
        wait(&mut rt, "GitHub account choices", |rt| {
            focused(rt).as_deref() == Some("menu-item-0") && shows(rt, "Needs permission")
        });
        if keyboard {
            key(&mut rt, Key::Down);
            wait(&mut rt, "permission row selected", |rt| {
                focused(rt).as_deref() == Some("menu-item-1")
            });
            key(&mut rt, Key::Enter);
        } else {
            press(&mut rt, "menu-item-1");
        }
        wait(&mut rt, "permission explanation", |rt| {
            shows(rt, "The GitHub App can’t read files in oak-studio.")
        });
        assert_eq!(focused(&rt).as_deref(), Some(account.as_str()));
        assert!(rect_of(&rt, &Action::RepositoryMenu.id()).is_none());
        assert!(adds(&rt).is_empty());
    }
}

#[test]
fn projects_each_new_folder_menu_gives_the_keyboard_back_to_the_control_that_opened_it() {
    let mut rt = new_window();
    Plan::new().with_vault().play(&mut rt);
    form_with(&mut rt, GITHUB);
    let account = Action::AccountMenu.id();
    wait(&mut rt, "rect_of(rt, &account).is_some()", |rt| {
        rect_of(rt, &account).is_some()
    });
    for (opener, item) in [
        (Action::StartMenu.id(), None),
        (account.clone(), None),
        (account, Some("menu-item-0")),
        (Action::RepositoryMenu.id(), None),
        (Action::RepositoryMenu.id(), Some("menu-item-0")),
    ] {
        wait(&mut rt, "enabled(rt, &opener) == Some(true)", |rt| {
            enabled(rt, &opener) == Some(true)
        });
        tab_to(&mut rt, &opener);
        key(&mut rt, Key::Enter);
        wait(&mut rt, "rt.state.windows.first().menu.is_some()", |rt| {
            rt.state.windows.first().menu.is_some()
        });
        match item {
            // Picked from the keyboard.
            Some(item) => {
                wait(&mut rt, "focused(rt).as_deref() == Some(item)", |rt| {
                    focused(rt).as_deref() == Some(item)
                });
                key(&mut rt, Key::Enter);
            }
            None => key(&mut rt, Key::Escape),
        }
        settle(&mut rt, 3);
        assert!(rt.state.windows.first().menu.is_none(), "{opener}: closed");
        assert_eq!(focused(&rt).as_deref(), Some(opener.as_str()), "{opener}");
    }
}

/// The pictures of a form on this computer draw Add as it is while the
/// app is connected to this computer's daemon. A press on it still finds
/// no route and sends nothing; a window with no connection and no
/// picture's mark draws Add off.
#[test]
fn projects_a_window_with_no_connection_offers_no_add_and_its_picture_sends_nothing() {
    let show = crate::panes::projects::FOLDER_SCENES
        .iter()
        .find(|(name, _)| *name == "projects-folder-empty")
        .expect("the picture of a new empty folder")
        .1;
    for pictured in [false, true] {
        let mut rt = crate::screen_tests::window_of((1280., 800.));
        rt.update(|s, _| show(s));
        rt.update(move |s, _| {
            let form = s.panes.projects.form.as_mut().expect("the picture's form");
            form.new.pictured = pictured;
        });
        settle(&mut rt, 4);
        assert_eq!(enabled(&rt, ADD), Some(pictured), "pictured: {pictured}");
        crate::gate::take_authorized();
        pass(&mut rt, 0.6);
        press(&mut rt, ADD);
        settle(&mut rt, 8);
        assert!(
            crate::gate::take_authorized()
                .iter()
                .all(|operation| operation.kind != "project.folder_add"),
            "pictured: {pictured}: an Add was authorized"
        );
        assert!(
            rt.state
                .panes
                .projects
                .folders
                .owner
                .view("local", "", super::super::scenes::CK)
                .is_none(),
            "pictured: {pictured}: an Add went"
        );
    }
}

/// Each menu opens under its choice. The GitHub account menu fits its rows;
/// the source and repository menus use a fixed width in the value column.
#[test]
fn projects_each_new_folder_menu_stands_under_its_choice_and_fits_the_column() {
    use crate::ui::scale::PROJECTS_LABEL_TRACK;
    for (name, opener) in [
        ("projects-folder-source", Action::StartMenu.id()),
        ("projects-folder-git-accounts", Action::AccountMenu.id()),
        ("projects-folder-git-first", Action::RepositoryMenu.id()),
        ("projects-folder-git-last", Action::RepositoryMenu.id()),
    ] {
        let show = crate::panes::projects::FOLDER_SCENES
            .iter()
            .find(|(scene, _)| *scene == name)
            .expect("the picture")
            .1;
        for size in [(980., 640.), (1280., 800.), (1728., 1080.)] {
            let mut rt = crate::screen_tests::window_of(size);
            rt.update(|s, _| show(s));
            settle(&mut rt, 8);
            let at = format!("{name} at {size:?}");
            let choice = rect_of(&rt, &opener).unwrap_or_else(|| panic!("{at}: the choice"));
            let form = rect_of(&rt, "projects-form").unwrap_or_else(|| panic!("{at}: the form"));
            let row = rect_of(&rt, "menu-item-0").unwrap_or_else(|| panic!("{at}: the menu"));
            assert_eq!(
                row[3],
                crate::ui::scale::CONTROL_LARGE,
                "{at}: chooser row height"
            );
            let column = form[2] - PROJECTS_LABEL_TRACK;
            // A row stands inside the menu's padding, a few points in.
            let inset = row[0] - choice[0];
            assert!(
                (0. ..=8.).contains(&inset),
                "{at}: the menu starts {inset} pt from its choice"
            );
            if opener == Action::AccountMenu.id() {
                assert!(
                    row[2] + inset <= column,
                    "{at}: the account menu exceeds its column"
                );
                assert!(
                    row[2] + inset > choice[2],
                    "{at}: the account menu is no wider than its choice"
                );
            } else {
                let width = column.min(super::super::folders::MENU_WIDEST);
                assert!(
                    row[2] <= width && row[2] >= width - 16.,
                    "{at}: a row is {} pt wide in a menu of {width} pt",
                    row[2]
                );
            }
            assert!(row[1] > choice[1], "{at}: the menu stands under its choice");
        }
    }
}
