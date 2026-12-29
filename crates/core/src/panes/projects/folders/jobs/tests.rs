use std::time::Instant;

use serde_json::json;

use super::super::progress::LIST_NOT_UPDATED;
use super::*;
use crate::wire::{
    Op,
    projects::folder_jobs::{Added, Contents, Counts, FailReason, Unconfirmed},
};

const ME: &str = "ada";
const OTHER: &str = "grace";
const WORKSPACE: &str = "wk-studio";

fn here() -> Computer {
    Computer {
        machine: "m-studio".into(),
        pairing: None,
    }
}

fn workshop(pairing: &str) -> Computer {
    Computer {
        machine: "m-workshop".into(),
        pairing: Some(pairing.into()),
    }
}

fn attempt_on(computer: Computer, key: &str) -> Attempt {
    Attempt::new(ME, computer, WORKSPACE, "garden", NewSource::Empty, key).unwrap()
}

fn attempt(key: &str) -> Attempt {
    attempt_on(here(), key)
}

fn status(state: JobState) -> JobStatus {
    let contents =
        matches!(state, JobState::Registering { .. } | JobState::Done(_)).then_some(Contents {
            has_submodules: false,
            has_lfs: false,
        });
    JobStatus {
        job_id: "job-1".into(),
        state,
        counts: Counts::default(),
        contents,
    }
}

fn done() -> JobState {
    JobState::Done(Added {
        project_id: "pj-garden".into(),
        path: "/srv/work/garden".into(),
    })
}

fn started_job() -> Answer<Started, AddRefusal> {
    Answer::Reply(Started {
        job_id: "job-1".into(),
    })
}

struct World {
    owner: Owner,
    now: Instant,
}

impl World {
    fn new() -> Self {
        Self {
            owner: Owner::default(),
            now: Instant::now(),
        }
    }

    /// A job started on this computer, with its watch open and its first
    /// read answered `cloning`.
    fn running() -> (Self, JobRef) {
        let mut world = Self::new();
        world.owner.dispatch(attempt("key-1")).unwrap();
        assert_eq!(
            world.owner.answered(&here(), "key-1", started_job()),
            Answered::Started
        );
        let job = world.job();
        assert_eq!(world.demand(), [Demand::Watch(here())]);
        world.owner.watch_opened(&here());
        assert_eq!(world.demand(), [Demand::Read(job.clone())]);
        world.read(&job, Answer::Reply(status(JobState::Cloning)));
        (world, job)
    }

    fn job(&self) -> JobRef {
        self.owner.job_ref(ME, "m-studio", WORKSPACE).unwrap()
    }

    fn demand(&mut self) -> Vec<Demand> {
        self.owner.demand(ME, self.now)
    }

    fn read(&mut self, job: &JobRef, answer: Answer<JobStatus, String>) {
        self.owner.job_read(job, answer, self.now);
    }

    fn view(&self) -> JobView<'_> {
        match self.owner.view(ME, "m-studio", WORKSPACE).unwrap().shown {
            Shown::Job(job) => job,
            shown => panic!("not a job: {shown:?}"),
        }
    }

    fn state(&self) -> Option<JobState> {
        self.view().status.map(|status| status.state.clone())
    }
}

#[test]
fn project_clone_pause_keeps_the_latest_deadline_from_matching_terminal_replies() {
    let mut world = World::new();
    let installation_id = 4;
    let old = workshop("pairing");
    let recent = here();
    let start = |owner: &mut Owner, computer: &Computer, key: &str, repository: &str| {
        let attempt = Attempt::new(
            ME,
            computer.clone(),
            WORKSPACE,
            "garden",
            NewSource::Github {
                installation_id,
                repository: repository.into(),
            },
            key,
        )
        .unwrap();
        owner.dispatch(attempt).unwrap();
        assert_eq!(
            owner.answered(computer, key, started_job()),
            Answered::Started
        );
        owner.job_ref(ME, &computer.machine, WORKSPACE).unwrap()
    };
    let old_job = start(&mut world.owner, &old, "old", "lab/old");
    let recent_job = start(&mut world.owner, &recent, "recent", "lab/recent");
    assert_eq!(world.demand().len(), 2);
    world.owner.watch_opened(&old);
    world.owner.watch_opened(&recent);
    assert_eq!(world.demand().len(), 2);

    let limited = |secs| {
        status(JobState::Failed(FailReason::RateLimited {
            retry_after: Some(Duration::from_secs(secs)),
        }))
    };
    world.read(&recent_job, Answer::Reply(limited(60)));
    let expected = world.now + Duration::from_secs(60);
    world.now += Duration::from_secs(5);
    world.read(&old_job, Answer::Reply(limited(1)));
    world.read(&recent_job, Answer::Reply(limited(90)));
    let pause = world
        .owner
        .clone_pause(ME, installation_id, world.now)
        .expect("a terminal clone failure pauses its installation");
    assert_eq!(
        pause.until, expected,
        "older and duplicate replies leave the deadline alone"
    );
    assert_eq!(
        pause.delay,
        Duration::from_secs(60),
        "the form does not count down"
    );
    assert!(
        world
            .owner
            .clone_pause(OTHER, installation_id, world.now)
            .is_none()
    );
    assert!(
        world
            .owner
            .clone_pause(ME, installation_id + 1, world.now)
            .is_none()
    );
    assert_eq!(world.owner.wake(ME, world.now), Some(expected));
    assert_eq!(world.owner.wake(OTHER, world.now), None);

    world.now = expected;
    assert!(
        world.demand().is_empty(),
        "the deadline does not send anything"
    );
    assert_eq!(world.owner.wake(ME, world.now), None);
    assert!(
        world
            .owner
            .clone_pause(ME, installation_id, world.now)
            .is_none()
    );
}

#[test]
fn project_folders_an_attempt_takes_a_key_of_1_to_512_bytes_and_a_valid_name() {
    let make = |name: &str, key: &str| {
        Attempt::new(ME, here(), WORKSPACE, name, NewSource::Empty, key).is_some()
    };
    assert!(make("garden", "k"));
    assert!(make("garden", &"k".repeat(512)));
    assert!(!make("garden", ""));
    assert!(!make("garden", &"k".repeat(513)));
    assert!(!make(" garden", "k"), "names are never trimmed");
    assert!(!make("con", "k"));
    assert!(Attempt::new("", here(), WORKSPACE, "garden", NewSource::Empty, "k").is_none());
    assert!(Attempt::new(ME, here(), "", "garden", NewSource::Empty, "k").is_none());
    let sent = attempt("key-1");
    assert_eq!(sent.request().request().op(), Op::ProjectFolderAdd);
    assert_eq!(
        sent.request().request().params(),
        &json!({
            "workspace_id": WORKSPACE,
            "name": "garden",
            "source": {"kind": "empty"},
            "request_key": "key-1",
        })
    );
}

#[test]
fn project_folders_a_form_closed_before_its_add_went_sends_nothing() {
    let mut world = World::new();
    let _drawn = attempt("key-1");
    assert!(world.demand().is_empty());
    assert!(world.owner.view(ME, "m-studio", WORKSPACE).is_none());
    assert_eq!(world.owner.wake(ME, world.now), None);
}

#[test]
fn project_folders_each_workspace_and_computer_holds_one_live_job() {
    let mut world = World::new();
    let request = world.owner.dispatch(attempt("key-1")).unwrap();
    assert_eq!(&request, attempt("key-1").request());
    assert!(matches!(
        world.owner.view(ME, "m-studio", WORKSPACE).unwrap().shown,
        Shown::Sending
    ));
    assert_eq!(world.owner.dispatch(attempt("key-2")), Err(Busy::Held));
    world.owner.answered(&here(), "key-1", started_job());
    assert_eq!(
        world.owner.dispatch(attempt("key-2")),
        Err(Busy::Held),
        "a second Add shows the existing job"
    );
    // The same workspace on another computer, with the same name, is apart.
    assert!(
        world
            .owner
            .dispatch(attempt_on(workshop("pair-1"), "key-3"))
            .is_ok()
    );
    assert_eq!(
        world.owner.try_again(ME, &here(), WORKSPACE),
        None,
        "a started job is never added again"
    );
}

#[test]
fn project_folders_refusals_end_the_add_and_a_new_add_takes_a_new_key() {
    let refusals = [
        (AddRefusal::FolderExists, Refusal::FolderExists),
        (AddRefusal::GitMissing, Refusal::GitMissing),
        (
            AddRefusal::WorkspaceFolderMissing,
            Refusal::WorkspaceFolderMissing,
        ),
        (
            AddRefusal::NotConfirmed(Unconfirmed::Declined),
            Refusal::NotConfirmed(Unconfirmed::Declined),
        ),
    ];
    for (code, refusal) in refusals {
        let mut world = World::new();
        world.owner.dispatch(attempt("key-1")).unwrap();
        assert_eq!(
            world
                .owner
                .answered(&here(), "key-1", Answer::Refused(code.clone())),
            Answered::Refused(refusal)
        );
        assert!(world.owner.view(ME, "m-studio", WORKSPACE).is_none());
        assert_eq!(
            world.owner.dispatch(attempt("key-1")),
            Err(Busy::KeyUsed),
            "identical inputs still take a new key: {code:?}"
        );
        assert!(world.owner.dispatch(attempt("key-2")).is_ok());
    }
}

#[test]
fn project_folders_a_key_conflict_is_never_retried_and_its_key_is_disallowed() {
    for code in [
        AddRefusal::KeyReused,
        AddRefusal::RootKeyConflict,
        AddRefusal::ProjectNotFound,
    ] {
        let mut world = World::new();
        world.owner.dispatch(attempt("key-1")).unwrap();
        assert_eq!(
            world
                .owner
                .answered(&here(), "key-1", Answer::Refused(code.clone())),
            Answered::Refused(Refusal::KeyConflict),
            "{code:?}"
        );
        assert_eq!(world.owner.try_again(ME, &here(), WORKSPACE), None);
        assert_eq!(world.owner.dispatch(attempt("key-1")), Err(Busy::KeyUsed));
    }
}

#[test]
fn project_folders_an_unanswered_add_is_kept_and_tried_again_only_as_it_was() {
    for lost in [
        Answer::Lost(Lost::Unknown),
        Answer::Unreadable,
        Answer::Refused(AddRefusal::Other("internal".into())),
    ] {
        let mut world = World::new();
        world
            .owner
            .dispatch(attempt_on(workshop("pair-1"), "key-1"))
            .unwrap();
        assert_eq!(
            world
                .owner
                .answered(&workshop("pair-1"), "key-1", lost.clone()),
            Answered::Unresolved,
            "{lost:?}"
        );
        let view = world.owner.view(ME, "m-workshop", WORKSPACE).unwrap();
        assert!(matches!(view.shown, Shown::Unresolved { retrying: false }));
        assert_eq!(
            world
                .owner
                .dispatch(attempt_on(workshop("pair-1"), "key-2")),
            Err(Busy::Held),
            "never a second job"
        );
        assert_eq!(
            world.owner.try_again(OTHER, &workshop("pair-1"), WORKSPACE),
            None,
            "another person"
        );
        assert_eq!(
            world.owner.try_again(ME, &workshop("pair-2"), WORKSPACE),
            None,
            "another pairing"
        );
        let again = world
            .owner
            .try_again(ME, &workshop("pair-1"), WORKSPACE)
            .unwrap();
        assert_eq!(
            &again,
            attempt_on(workshop("pair-1"), "key-1").request(),
            "the same request with the same key"
        );
        assert_eq!(
            world.owner.try_again(ME, &workshop("pair-1"), WORKSPACE),
            None,
            "one at a time"
        );
        assert!(matches!(
            world.owner.view(ME, "m-workshop", WORKSPACE).unwrap().shown,
            Shown::Unresolved { retrying: true }
        ));
        assert_eq!(
            world
                .owner
                .answered(&workshop("pair-1"), "key-1", Answer::Lost(Lost::NotSent)),
            Answered::Unresolved,
            "a retry that never left leaves it unanswered"
        );
        assert!(
            world
                .owner
                .try_again(ME, &workshop("pair-1"), WORKSPACE)
                .is_some()
        );
    }
}

#[test]
fn project_folders_a_late_success_takes_precedence() {
    let mut world = World::new();
    world.owner.dispatch(attempt("key-1")).unwrap();
    world
        .owner
        .answered(&here(), "key-1", Answer::Lost(Lost::Unknown));
    world.owner.try_again(ME, &here(), WORKSPACE).unwrap();
    assert_eq!(
        world.owner.answered(&here(), "key-1", started_job()),
        Answered::Started
    );
    assert_eq!(
        world
            .owner
            .answered(&here(), "key-1", Answer::Refused(AddRefusal::FolderExists)),
        Answered::Ignored,
        "a later answer never replaces the job"
    );
    assert_eq!(
        world
            .owner
            .answered(&here(), "key-1", Answer::Lost(Lost::Unknown)),
        Answered::Ignored
    );
    assert_eq!(world.view().id, "job-1");
    assert_eq!(
        world.owner.answered(&here(), "key-9", started_job()),
        Answered::Ignored,
        "no Add went with that key"
    );
}

#[test]
fn project_folders_an_add_that_never_left_leaves_nothing() {
    let mut world = World::new();
    world.owner.dispatch(attempt("key-1")).unwrap();
    assert_eq!(
        world
            .owner
            .answered(&here(), "key-1", Answer::Lost(Lost::NotSent)),
        Answered::NotSent
    );
    assert!(world.owner.view(ME, "m-studio", WORKSPACE).is_none());
    assert!(world.owner.dispatch(attempt("key-2")).is_ok());
}

#[test]
fn project_folders_the_watch_opens_before_the_first_read_and_notices_merge() {
    let mut world = World::new();
    world.owner.dispatch(attempt("key-1")).unwrap();
    assert!(
        world.demand().is_empty(),
        "nothing to follow before it starts"
    );
    world.owner.answered(&here(), "key-1", started_job());
    let job = world.job();
    assert_eq!(world.demand(), [Demand::Watch(here())]);
    assert!(world.demand().is_empty(), "no read until the watch opened");
    world.owner.watch_opened(&here());
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.owner.notice(&here());
    world.owner.notice(&here());
    assert!(world.demand().is_empty(), "one read out at a time");
    world.read(&job, Answer::Reply(status(JobState::Preparing)));
    assert_eq!(
        world.demand(),
        [Demand::Read(job.clone())],
        "the notices made one read"
    );
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    for _ in 0..120 {
        assert!(world.demand().is_empty(), "no reads beyond the owed ones");
    }
    assert_eq!(world.owner.wake(ME, world.now), None);
    assert_eq!(world.state(), Some(JobState::Cloning));
}

#[test]
fn project_folders_a_refused_watch_still_lets_the_first_read_go() {
    let mut world = World::new();
    world.owner.dispatch(attempt("key-1")).unwrap();
    world.owner.answered(&here(), "key-1", started_job());
    let job = world.job();
    assert_eq!(world.demand(), [Demand::Watch(here())]);
    world.owner.watch_ended(&here(), false, world.now);
    assert_eq!(world.demand(), [Demand::Read(job)]);
    assert_eq!(
        world.owner.wake(ME, world.now),
        Some(world.now + REOPEN_AFTER)
    );
}

#[test]
fn project_folders_a_watch_opens_again_after_a_doubling_wait_and_reads_on_reopen() {
    let (mut world, job) = World::running();
    let mut waits = Vec::new();
    for _ in 0..8 {
        world.owner.watch_ended(&here(), false, world.now);
        let wake = world.owner.wake(ME, world.now).unwrap();
        waits.push((wake - world.now).as_secs());
        assert!(world.demand().is_empty(), "nothing before the wait ends");
        world.now = wake;
        assert_eq!(world.demand(), [Demand::Watch(here())]);
        world.owner.watch_opened(&here());
        assert_eq!(
            world.demand(),
            [Demand::Read(job.clone())],
            "read on reopen"
        );
        world.read(&job, Answer::Reply(status(JobState::Cloning)));
    }
    assert_eq!(waits, [1, 2, 4, 8, 16, 32, 60, 60]);
    world.owner.notice(&here());
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    world.owner.watch_ended(&here(), false, world.now);
    assert_eq!(
        world.owner.wake(ME, world.now),
        Some(world.now + REOPEN_AFTER),
        "a notice starts the wait over"
    );
    world.now += REOPEN_AFTER;
    world.demand();
    world.owner.watch_opened(&here());
    world.owner.watch_ended(&here(), true, world.now);
    assert_eq!(
        world.owner.wake(ME, world.now),
        Some(world.now + REOPEN_AFTER),
        "a clean end waits REOPEN_AFTER"
    );
}

#[test]
fn project_folders_a_failed_read_keeps_the_progress_and_backs_off_that_read_only() {
    let (mut world, job) = World::running();
    world.owner.notice(&here());
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(&job, Answer::Lost(Lost::Unknown));
    assert!(world.view().progress_failed);
    assert_eq!(world.state(), Some(JobState::Cloning), "the progress stays");
    let mut waits = Vec::new();
    for answer in [
        Answer::Unreadable,
        Answer::Refused("internal".into()),
        Answer::Lost(Lost::NotSent),
    ] {
        let wake = world.owner.wake(ME, world.now).unwrap();
        waits.push((wake - world.now).as_secs());
        assert!(world.demand().is_empty());
        world.now = wake;
        assert_eq!(world.demand(), [Demand::Read(job.clone())]);
        world.read(&job, answer);
        assert!(world.view().progress_failed);
    }
    assert_eq!(waits, [1, 2, 4]);
    world.now = world.owner.wake(ME, world.now).unwrap();
    world.demand();
    world.read(&job, Answer::Reply(status(done())));
    assert!(!world.view().progress_failed);
    assert_eq!(
        world.state(),
        Some(done()),
        "the end is read, with no write"
    );
}

#[test]
fn project_folders_an_ended_job_asks_for_nothing_but_its_one_list_read() {
    let (mut world, job) = World::running();
    world.owner.notice(&here());
    world.demand();
    world.read(&job, Answer::Reply(status(done())));
    let demands = world.demand();
    let [
        Demand::Readback {
            job: read_for,
            read,
        },
    ] = demands.as_slice()
    else {
        panic!("one list read: {demands:?}")
    };
    assert_eq!(read_for, &job);
    let read = *read;
    assert!(!world.owner.wants_watch(&here()), "the watch closes");
    let listing: Listing = serde_json::from_value(json!({
        "projects": [{"projectId": "pj-garden", "name": "garden", "workspaceId": WORKSPACE}],
    }))
    .unwrap();
    world.owner.readback(&job, read, Some(&listing));
    assert_eq!(world.view().project, Some("pj-garden"));
    for _ in 0..120 {
        assert!(world.demand().is_empty());
        assert_eq!(world.owner.wake(ME, world.now), None);
    }
    world.owner.notice(&here());
    assert!(world.demand().is_empty(), "nothing is read after the end");
}

#[test]
fn project_folders_a_late_status_never_replaces_the_end() {
    let (mut world, job) = World::running();
    world.owner.notice(&here());
    world.demand();
    world.read(&job, Answer::Reply(status(JobState::Cancelled)));
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    world
        .owner
        .cancel_answered(&job, Answer::Reply(status(done())), world.now);
    assert_eq!(world.state(), Some(JobState::Cancelled));
}

#[test]
fn project_folders_view_project_waits_for_the_exact_project_in_the_same_workspace() {
    let (mut world, job) = World::running();
    world.owner.notice(&here());
    world.demand();
    world.read(&job, Answer::Reply(status(done())));
    let read = match world.demand().as_slice() {
        [Demand::Readback { read, .. }] => *read,
        other => panic!("{other:?}"),
    };
    assert_eq!(world.view().project, None, "off until the list shows it");
    let other_computer = JobRef {
        computer: workshop("pair-1"),
        ..job.clone()
    };
    let right: Listing = serde_json::from_value(json!({
        "projects": [{"projectId": "pj-garden", "name": "garden", "workspaceId": WORKSPACE}],
    }))
    .unwrap();
    world.owner.readback(&other_computer, read, Some(&right));
    world.owner.readback(&job, read + 1, Some(&right));
    assert_eq!(
        world.view().project,
        None,
        "rows from elsewhere or another read"
    );
    let same_name: Listing = serde_json::from_value(json!({
        "projects": [{
            "projectId": "pj-other",
            "name": "garden",
            "workspaceId": WORKSPACE,
            "roots": ["/srv/work/garden"],
        }],
    }))
    .unwrap();
    world.owner.readback(&job, read, Some(&same_name));
    assert_eq!(world.view().project, None, "never found by name or folder");
    assert!(world.view().list_failed);
    assert_eq!(
        LIST_NOT_UPDATED,
        "The project was added, but the list couldn\u{2019}t be updated."
    );
    assert!(world.demand().is_empty(), "no list read until Check again");
    assert!(!world.owner.check_again(OTHER, &job));
    assert!(world.owner.check_again(ME, &job));
    let again = match world.demand().as_slice() {
        [Demand::Readback { read, .. }] => *read,
        other => panic!("one list read: {other:?}"),
    };
    assert!(world.demand().is_empty());
    let elsewhere: Listing = serde_json::from_value(json!({
        "projects": [{"projectId": "pj-garden", "name": "garden", "workspaceId": "wk-other"}],
    }))
    .unwrap();
    world.owner.readback(&job, again, Some(&elsewhere));
    assert!(world.view().list_failed, "another workspace");
    world.owner.check_again(ME, &job);
    let last = match world.demand().as_slice() {
        [Demand::Readback { read, .. }] => *read,
        other => panic!("{other:?}"),
    };
    world.owner.readback(&job, last, None);
    assert!(world.view().list_failed, "a failed read");
    world.owner.check_again(ME, &job);
    let found = match world.demand().as_slice() {
        [Demand::Readback { read, .. }] => *read,
        other => panic!("{other:?}"),
    };
    world.owner.readback(&job, found, Some(&right));
    assert_eq!(world.view().project, Some("pj-garden"));
    assert!(!world.view().list_failed);
}

#[test]
fn project_folders_another_person_parks_the_job_until_the_same_person_returns() {
    let (mut world, job) = World::running();
    assert!(world.owner.demand(OTHER, world.now).is_empty());
    assert!(!world.owner.wants_watch(&here()), "the watch is dropped");
    assert!(world.owner.view(OTHER, "m-studio", WORKSPACE).is_none());
    assert_eq!(world.owner.job_ref(OTHER, "m-studio", WORKSPACE), None);
    assert_eq!(world.owner.cancel(OTHER, &job, true), None);
    assert!(!world.owner.check_again(OTHER, &job));
    assert!(!world.owner.dismiss(OTHER, &job));
    world.owner.notice(&here());
    assert!(world.owner.demand(OTHER, world.now).is_empty(), "no reads");
    assert_eq!(world.owner.wake(OTHER, world.now), None);
    // The same person again: the watch opens, and the job is read.
    assert_eq!(world.demand(), [Demand::Watch(here())]);
    world.owner.watch_opened(&here());
    assert_eq!(world.demand(), [Demand::Read(job)]);
}

#[test]
fn a_status_asked_before_the_cancel_cannot_confirm_that_the_cancel_failed() {
    let (mut world, job) = World::running();
    world.owner.notice(&here());
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.owner.cancel(ME, &job, true).unwrap();
    world
        .owner
        .cancel_answered(&job, Answer::Lost(Lost::Unknown), world.now);
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    assert_eq!(
        world.owner.cancel(ME, &job, true),
        None,
        "old progress was read before cancellation"
    );
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    assert!(world.owner.cancel(ME, &job, true).is_some());
}

#[test]
fn a_not_cancellable_reply_blocks_another_cancel_until_the_new_status() {
    let (mut world, job) = World::running();
    world.owner.cancel(ME, &job, true).unwrap();
    world.owner.cancel_answered(
        &job,
        Answer::Refused(CancelRefusal::NotCancellable),
        world.now,
    );
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    assert_eq!(world.owner.cancel(ME, &job, true), None);
    world.read(
        &job,
        Answer::Reply(status(JobState::Registering { unsettled: true })),
    );
    assert_eq!(world.owner.cancel(ME, &job, true), None);
}

#[test]
fn project_folders_cancel_goes_once_and_waits_for_the_actual_end() {
    let (mut world, job) = World::running();
    assert_eq!(world.owner.cancel(ME, &job, false), None, "not offered");
    let cancel = world.owner.cancel(ME, &job, true).unwrap();
    assert_eq!(cancel.op(), Op::ProjectFolderCancel);
    assert_eq!(cancel.params(), &json!({"job_id": "job-1"}));
    assert_eq!(world.view().cancel, Cancel::Pending);
    assert_eq!(world.owner.cancel(ME, &job, true), None, "sent once");
    world
        .owner
        .cancel_answered(&job, Answer::Reply(status(JobState::Cloning)), world.now);
    assert_eq!(world.view().cancel, Cancel::Pending, "still waiting");
    world.owner.notice(&here());
    world.demand();
    world.read(&job, Answer::Reply(status(JobState::Cancelled)));
    assert_eq!(world.view().cancel, Cancel::None);
    assert_eq!(world.state(), Some(JobState::Cancelled));
    assert!(world.demand().is_empty());
}

#[test]
fn project_folders_a_cancel_racing_the_end_shows_the_actual_end() {
    let (mut world, job) = World::running();
    world.owner.cancel(ME, &job, true).unwrap();
    world
        .owner
        .cancel_answered(&job, Answer::Reply(status(done())), world.now);
    assert_eq!(
        world.state(),
        Some(done()),
        "a late completion isn't a cancel"
    );
    assert_eq!(world.view().cancel, Cancel::None);
    assert!(matches!(
        world.demand().as_slice(),
        [Demand::Readback { .. }]
    ));
}

#[test]
fn project_folders_a_lost_cancel_reads_the_status_and_never_cancels_again_on_its_own() {
    for lost in [
        Answer::Lost(Lost::Unknown),
        Answer::Unreadable,
        Answer::Refused(CancelRefusal::Other("internal".into())),
    ] {
        let (mut world, job) = World::running();
        world.owner.cancel(ME, &job, true).unwrap();
        world.owner.cancel_answered(&job, lost, world.now);
        assert_eq!(
            world.view().cancel,
            Cancel::Unconfirmed { confirmed: false }
        );
        assert_eq!(world.owner.cancel(ME, &job, true), None);
        assert_eq!(world.demand(), [Demand::Read(job.clone())]);
        world.read(&job, Answer::Reply(status(JobState::Cloning)));
        assert_eq!(world.view().cancel, Cancel::Unconfirmed { confirmed: true });
        assert!(world.demand().is_empty(), "no cancel and no further read");
        assert!(world.owner.check_again(ME, &job));
        assert_eq!(world.demand(), [Demand::Read(job.clone())], "status only");
        world.read(&job, Answer::Reply(status(JobState::Cloning)));
        assert!(
            world.owner.cancel(ME, &job, true).is_some(),
            "the explicit Cancel works anew"
        );
    }
}

#[test]
fn project_folders_not_cancellable_always_reads_the_job_again() {
    let (mut world, job) = World::running();
    world.owner.cancel(ME, &job, true).unwrap();
    world.owner.cancel_answered(
        &job,
        Answer::Refused(CancelRefusal::NotCancellable),
        world.now,
    );
    assert_eq!(world.view().cancel, Cancel::None);
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(
        &job,
        Answer::Reply(status(JobState::Registering { unsettled: true })),
    );
    assert_eq!(world.owner.cancel(ME, &job, true), None, "registering");
}

#[test]
fn project_folders_a_cancel_that_never_left_changes_nothing() {
    let (mut world, job) = World::running();
    world.owner.cancel(ME, &job, true).unwrap();
    world
        .owner
        .cancel_answered(&job, Answer::Lost(Lost::NotSent), world.now);
    assert_eq!(world.view().cancel, Cancel::None);
    assert!(world.demand().is_empty());
}

#[test]
fn project_folders_registering_has_no_cancel_even_at_the_end_of_a_hold() {
    let (mut world, job) = World::running();
    // The hold started while cloning; the job moved on before it ended.
    world.owner.notice(&here());
    world.demand();
    world.read(
        &job,
        Answer::Reply(status(JobState::Registering { unsettled: false })),
    );
    assert_eq!(world.owner.cancel(ME, &job, true), None);
    assert!(!cancellable(&JobState::Registering { unsettled: true }));
    for state in [
        JobState::Preparing,
        JobState::Cloning,
        JobState::CheckingOut,
    ] {
        assert!(cancellable(&state));
    }
    let mut fresh = World::new();
    fresh.owner.dispatch(attempt("key-1")).unwrap();
    fresh.owner.answered(&here(), "key-1", started_job());
    let job = fresh.job();
    assert_eq!(
        fresh.owner.cancel(ME, &job, true),
        None,
        "no cancel before a status says it can be"
    );
}

#[test]
fn project_folders_a_pending_cancel_ends_when_the_job_starts_registering() {
    let (mut world, job) = World::running();
    world.owner.cancel(ME, &job, true).unwrap();
    world.owner.notice(&here());
    world.demand();
    world.read(
        &job,
        Answer::Reply(status(JobState::Registering { unsettled: false })),
    );
    assert_eq!(world.view().cancel, Cancel::None);
}

#[test]
fn project_folders_unreadable_progress_stops_and_check_again_only_reads() {
    let (mut world, job) = World::running();
    for _ in 0..3 {
        world.owner.notice(&here());
        assert_eq!(world.demand(), [Demand::Read(job.clone())]);
        world.read(&job, Answer::Unreadable);
        world.now += LONGEST_WAIT;
    }
    assert!(world.view().unreadable);
    assert!(world.owner.cancel(ME, &job, true).is_none());
    world.owner.notice(&here());
    assert!(world.demand().is_empty());
    assert!(world.owner.check_again(ME, &job));
    assert_eq!(world.demand(), [Demand::Watch(here())]);
    world.owner.watch_opened(&here());
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(&job, Answer::Lost(Lost::Unknown));
    assert!(
        world.view().unreadable,
        "Check again reads only once without a readable reply"
    );
    assert!(world.demand().is_empty());
    assert!(world.owner.check_again(ME, &job));
    assert_eq!(world.demand(), [Demand::Watch(here())]);
    world.owner.watch_opened(&here());
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(
        &job,
        Answer::Reply(status(JobState::Failed(FailReason::DiskFull))),
    );
    assert!(world.owner.dispatch(attempt("key-2")).is_ok());
}

#[test]
fn project_folders_an_ended_job_can_be_left_and_a_new_add_go() {
    let (mut world, job) = World::running();
    assert!(!world.owner.dismiss(ME, &job), "not while it runs");
    world.owner.notice(&here());
    world.demand();
    world.read(
        &job,
        Answer::Reply(status(JobState::Failed(FailReason::Interrupted))),
    );
    assert_eq!(
        world.owner.dispatch(attempt("key-1")),
        Err(Busy::KeyUsed),
        "its key went once"
    );
    assert!(
        world.owner.dispatch(attempt("key-2")).is_ok(),
        "a failed job doesn't hold the workspace"
    );
    let mut other = World::running().0;
    let job = other.job();
    other.owner.notice(&here());
    other.demand();
    other.read(&job, Answer::Reply(status(JobState::Cancelled)));
    assert!(other.owner.dismiss(ME, &job));
    assert!(other.owner.view(ME, "m-studio", WORKSPACE).is_none());
}

#[test]
fn project_folders_an_attempt_never_prints_its_address() {
    let address = super::super::address::check("https://example.org/studio/garden.git").unwrap();
    let attempt = Attempt::new(
        ME,
        here(),
        WORKSPACE,
        "garden",
        NewSource::Address(address),
        "key-1",
    )
    .unwrap();
    assert!(!format!("{attempt:?}").contains("example.org"));
}

#[test]
fn project_folders_a_fresh_read_after_not_cancellable_lets_cancel_go_again() {
    let (mut world, job) = World::running();
    world.owner.cancel(ME, &job, true).unwrap();
    world.owner.cancel_answered(
        &job,
        Answer::Refused(CancelRefusal::NotCancellable),
        world.now,
    );
    assert_eq!(
        world.view().cancel,
        Cancel::None,
        "a refusal claims no lost cancel"
    );
    assert!(!world.view().can_cancel);
    assert_eq!(world.owner.cancel(ME, &job, true), None);
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(&job, Answer::Reply(status(JobState::CheckingOut)));
    assert!(world.view().can_cancel);
    let again = world.owner.cancel(ME, &job, true).unwrap();
    assert_eq!(again.params(), &json!({"job_id": "job-1"}));
}

#[test]
fn project_folders_a_read_out_before_not_cancellable_cannot_reopen_cancel() {
    let (mut world, job) = World::running();
    world.owner.notice(&here());
    assert_eq!(
        world.demand(),
        [Demand::Read(job.clone())],
        "a read goes before the cancel"
    );
    world.owner.cancel(ME, &job, true).unwrap();
    world.owner.cancel_answered(
        &job,
        Answer::Refused(CancelRefusal::NotCancellable),
        world.now,
    );
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    assert_eq!(world.view().cancel, Cancel::None);
    assert!(!world.view().can_cancel, "the older read doesn't count");
    assert_eq!(world.owner.cancel(ME, &job, true), None);
    assert_eq!(world.demand(), [Demand::Read(job.clone())]);
    world.read(&job, Answer::Reply(status(JobState::Cloning)));
    assert!(world.view().can_cancel);
    assert!(world.owner.cancel(ME, &job, true).is_some());
}

#[test]
fn project_folders_an_older_read_still_shows_an_end_or_registering() {
    let answers = [
        Answer::Refused(CancelRefusal::NotCancellable),
        Answer::Lost(Lost::Unknown),
    ];
    let states = [
        JobState::Cancelled,
        done(),
        JobState::Failed(FailReason::CloneFailed),
        JobState::Registering { unsettled: false },
    ];
    for answer in answers {
        for state in states.clone() {
            let (mut world, job) = World::running();
            world.owner.notice(&here());
            world.demand();
            world.owner.cancel(ME, &job, true).unwrap();
            world.owner.cancel_answered(&job, answer.clone(), world.now);
            world.read(&job, Answer::Reply(status(state.clone())));
            assert_eq!(world.state(), Some(state.clone()), "{answer:?}");
            assert_eq!(world.view().cancel, Cancel::None, "{state:?}");
            assert!(!world.view().can_cancel, "{state:?}");
            assert_eq!(world.owner.cancel(ME, &job, true), None);
            if state.ended() {
                assert!(
                    !world
                        .demand()
                        .iter()
                        .any(|demand| matches!(demand, Demand::Read(_))),
                    "nothing is read after the end: {state:?}"
                );
            }
        }
    }
}

#[test]
fn project_folders_a_lost_or_refused_cancel_never_sends_another_on_its_own() {
    for answer in [
        Answer::Refused(CancelRefusal::NotCancellable),
        Answer::Refused(CancelRefusal::Other("internal".into())),
        Answer::Unreadable,
        Answer::Lost(Lost::Unknown),
    ] {
        let (mut world, job) = World::running();
        world.owner.cancel(ME, &job, true).unwrap();
        world.owner.cancel_answered(&job, answer.clone(), world.now);
        let mut reads = 0;
        for _ in 0..120 {
            for demand in world.demand() {
                let Demand::Read(read) = demand else {
                    panic!("only status reads: {demand:?}")
                };
                reads += 1;
                world.read(&read, Answer::Reply(status(JobState::Cloning)));
            }
            assert_ne!(world.view().cancel, Cancel::Pending, "{answer:?}");
        }
        assert_eq!(reads, 1, "one status read: {answer:?}");
        assert!(world.view().can_cancel, "the person may cancel again");
    }
}
