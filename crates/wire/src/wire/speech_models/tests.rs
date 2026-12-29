use std::time::{Duration, Instant};

use serde_json::Value;
use subc_client_rs::CallError;

use super::*;

/// A reply recorded from the engine.
macro_rules! recorded {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/model-download-1205/replies/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// A sample written by hand, for what no recording holds yet.
macro_rules! made_up {
    ($name:literal) => {
        include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/speech-models-made-up/",
            $name,
            ".json"
        ))
        .as_slice()
    };
}

/// The two models as the engine lists them, with neither installed.
const LIST: &str = fixture!("models-catalog-speech-v1-pretag/nothing-installed.json");
const BOTH: &str = fixture!("models-catalog-speech-v1-pretag/both-installed-with-speeds.json");
const SMALL_MAC: &str = fixture!("models-catalog-speech-v1-pretag/small-mac.json");
const QUEUED: &[u8] = made_up!("status-queued");
const DOWNLOADING: &[u8] = made_up!("status-downloading");
const VERIFYING: &[u8] = made_up!("status-verifying");
const CANCELLED: &[u8] = made_up!("status-cancelled");
const NETWORK: &[u8] = made_up!("status-failed-network");
const FORGOTTEN: &[u8] = made_up!("refused-unknown-job");

const QWEN: &str = "qwen3-asr-1.7b";
const PARAKEET: &str = "parakeet-tdt-0.6b-v3";
const JOB: &str = "job_00000000000000000000000000000001";

fn lost() -> Result<Vec<u8>, CallError> {
    Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
        "no answer",
    ))))
}

fn status(body: &[u8]) -> Status {
    match status_reply(Ok(body.to_vec())) {
        Followed::Stands(status) => status,
        other => panic!("{other:?}"),
    }
}

/// The reply that a recorded exchange holds.
fn response(exchange: &str) -> Value {
    let mut exchange: Value = serde_json::from_str(exchange).unwrap();
    exchange["response"].take()
}

fn read_list(exchange: &str) -> Vec<Model> {
    catalog(response(exchange).to_string().as_bytes()).unwrap()
}

/// The list with `edit` made to the row of `id`.
fn list_with(id: &str, edit: impl Fn(&mut Value)) -> Vec<Model> {
    let mut reply = response(LIST);
    let rows = reply["result"]["models"].as_array_mut().unwrap();
    edit(rows.iter_mut().find(|row| row["id"] == id).unwrap());
    catalog(reply.to_string().as_bytes()).unwrap()
}

fn list() -> Vec<Model> {
    read_list(LIST)
}

fn installed(id: &str) -> Vec<Model> {
    list_with(id, |row| row["install_state"] = "installed".into())
}

/// The models with a clock of their own, and the reads they asked for.
struct Kept {
    models: Models,
    now: Instant,
}

impl Kept {
    fn new() -> Self {
        Self {
            models: Models::shown(list()),
            now: Instant::now(),
        }
    }

    fn reads(&mut self) -> Vec<Ask> {
        self.models.next_reads(true, self.now)
    }

    /// Answers the read of the list that is due.
    fn list(&mut self, answer: Result<Vec<Model>, Unread>) -> bool {
        let ticket = self
            .reads()
            .into_iter()
            .find_map(|ask| match ask {
                Ask::List(ticket) => Some(ticket),
                Ask::Job { .. } => None,
            })
            .expect("the list is due");
        self.models.list_answered(ticket, answer)
    }

    fn job(&mut self, answer: Followed) -> bool {
        self.models.job_answered(QWEN, JOB, answer, self.now)
    }

    fn state(&self) -> Option<JobState> {
        self.models.job(QWEN).map(|job| job.state)
    }

    fn press(&mut self, key: &str) -> Option<Write> {
        self.models.download(QWEN, || key.to_owned())
    }
}

fn download(key: &str) -> Write {
    Write::Download { key: key.into() }
}

#[test]
fn every_recorded_reply_is_read() {
    // Those rows are for other work than speech, so none of them is kept; as
    // rows for speech they read.
    for (body, state) in [
        (recorded!("models-catalog-installed"), Install::Installed),
        (
            recorded!("models-catalog-not-installed"),
            Install::NotInstalled,
        ),
    ] {
        assert_eq!(catalog(body), Ok(Vec::new()));
        let speech = String::from_utf8(body.to_vec())
            .unwrap()
            .replace("\"task\": \"embed\"", "\"task\": \"transcribe\"");
        let rows = catalog(speech.as_bytes()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].install_state, state);
        assert!(rows[0].runs() && rows[0].size().is_some());
        assert_eq!(rows[0].languages, None, "a member this engine didn't send");
    }
    let committed = status(recorded!("model-status-committed"));
    assert_eq!(committed.state, JobState::Committed);

    let start = download("key");
    for (body, state) in [
        (recorded!("models-download-queued"), JobState::Queued),
        (recorded!("models-download-installed"), JobState::Committed),
    ] {
        assert!(
            matches!(answer(&start, Ok(body.to_vec())), Answer::Job(status) if status.state == state)
        );
    }
    for body in [
        recorded!("models-download-lane-id-refused"),
        recorded!("models-download-unknown"),
    ] {
        assert_eq!(
            answer(&start, Ok(body.to_vec())),
            Answer::Refused(Refusal::Unknown)
        );
    }
    let removed = recorded!("models-remove");
    assert_eq!(
        answer(&Write::Remove, Ok(removed.to_vec())),
        Answer::Removed
    );
}

#[test]
fn the_recorded_rows_say_what_each_model_is() {
    let rows = list();
    let ids: Vec<_> = rows.iter().map(|row| row.id.as_str()).collect();
    assert_eq!(ids, [PARAKEET, QWEN]);
    let [parakeet, qwen] = &rows[..] else {
        panic!("two rows");
    };
    assert!(parakeet.runs() && qwen.runs());
    assert!(!parakeet.on_disk() && !qwen.on_disk());
    assert_eq!(qwen.languages.as_ref().unwrap().len(), 22);
    assert_eq!(parakeet.languages.as_ref().unwrap().len(), 25);
    assert_eq!(qwen.publisher.as_deref(), Some("Qwen (Alibaba)"));
    assert!(
        parakeet
            .note
            .as_ref()
            .unwrap()
            .ends_with("wrong text then.")
    );
    assert_eq!(qwen.size(), Some(4_703_055_333));
    assert_eq!(qwen.seconds_per_minute, None, "nothing was checked yet");

    let both = read_list(BOTH);
    assert!(both.iter().all(|row| row.installed()));
    // Parakeet's row holds one speed for each of its two engines, too.
    let speeds: Vec<_> = both.iter().map(|row| row.seconds_per_minute).collect();
    assert_eq!(speeds, [Some(0.5), Some(6.7)]);

    let small = read_list(SMALL_MAC);
    assert!(small[0].runs() && !small[1].runs());
    assert_eq!(small[1].reason(), Reason::DeviceBelowFloor);
    assert_eq!(small[1].size(), None, "nothing of it could be downloaded");
}

#[test]
fn one_unreadable_row_leaves_the_others() {
    let broken = list_with(PARAKEET, |row| row["backends"] = "none".into());
    assert_eq!(broken.len(), 1);
    assert_eq!(broken[0].id, QWEN);
    // A state and a reason newer than this app are no reason to leave it out.
    let newer = list_with(PARAKEET, |row| {
        row["install_state"] = "mending".into();
        for backend in row["backends"].as_array_mut().unwrap() {
            backend["runnable"] = false.into();
            backend["reason"] = "moon_too_full".into();
        }
    });
    assert_eq!(newer[0].install_state, Install::Unknown);
    assert_eq!(newer[0].reason(), Reason::Unknown);
}

#[test]
fn a_size_of_nothing_is_an_unknown_size() {
    let none = list_with(QWEN, |row| row["download_bytes"] = 0.into());
    assert_eq!(none[1].size(), None);
    let absent = list_with(QWEN, |row| {
        row.as_object_mut().unwrap().remove("download_bytes");
    });
    assert_eq!(absent[1].size(), None);
}

/// A row says for every kind of graphics chip why it doesn't work, and most of
/// that is about other computers.
#[test]
fn the_reason_given_is_the_one_about_this_computer() {
    let because = |reasons: [&str; 3]| {
        list_with(QWEN, |row| {
            let backends = row["backends"].as_array_mut().unwrap();
            for (backend, reason) in backends.iter_mut().zip(reasons) {
                backend["runnable"] = false.into();
                backend["reason"] = reason.into();
            }
        })[1]
            .clone()
    };
    let elsewhere = "not_supported_on_platform";
    for (reasons, reason) in [
        (
            ["device_below_floor", elsewhere, elsewhere],
            Reason::DeviceBelowFloor,
        ),
        (
            [elsewhere, "driver_missing", "device_missing"],
            Reason::DriverMissing,
        ),
        (
            [elsewhere, "device_missing", "worker_missing"],
            Reason::WorkerMissing,
        ),
        ([elsewhere; 3], Reason::NotSupportedOnPlatform),
    ] {
        let model = because(reasons);
        assert!(!model.runs());
        assert_eq!(model.reason(), reason, "{reasons:?}");
    }
    let one = list_with(QWEN, |row| {
        row["backends"][1]["reason"] = "driver_missing".into()
    });
    assert!(one[1].runs(), "one way that works is enough");
}

#[test]
fn every_state_and_failure_of_a_download_is_read() {
    let progress = Progress {
        done: 2_100_000_000,
        total: 4_703_055_333,
    };
    for (body, state) in [
        (QUEUED, JobState::Queued),
        (DOWNLOADING, JobState::Downloading(progress)),
        (VERIFYING, JobState::Verifying),
        (CANCELLED, JobState::Cancelled),
        (NETWORK, JobState::Failed(Failure::Interrupted)),
        (
            made_up!("status-failed-http-status"),
            JobState::Failed(Failure::Interrupted),
        ),
        (
            made_up!("status-failed-module-restarted"),
            JobState::Failed(Failure::Interrupted),
        ),
        (
            made_up!("status-failed-storage-full"),
            JobState::Failed(Failure::NoSpace),
        ),
        (
            made_up!("status-failed-artifact-invalid"),
            JobState::Failed(Failure::Damaged),
        ),
        (
            made_up!("status-failed-model-loading"),
            JobState::Failed(Failure::Other),
        ),
    ] {
        assert_eq!(status(body).state, state);
        assert_eq!(status(body).job, JOB);
    }
    // A step newer than this app is waited through, never taken for an end.
    let newer = String::from_utf8(QUEUED.to_vec())
        .unwrap()
        .replace("queued", "unpacking");
    assert_eq!(status(newer.as_bytes()).state, JobState::Queued);
    assert_eq!(status_reply(Ok(FORGOTTEN.to_vec())), Followed::Unknown);
    assert_eq!(status_reply(lost()), Followed::Unread);
}

#[test]
fn a_refused_removal_says_what_holds_the_model() {
    let refused = |body: &[u8]| answer(&Write::Remove, Ok(body.to_vec()));
    assert_eq!(
        refused(made_up!("refused-in-use-by-a-model")),
        Answer::Refused(Refusal::InUse(Some(QWEN.into())))
    );
    assert_eq!(
        refused(made_up!("refused-in-use-by-a-request")),
        Answer::Refused(Refusal::InUse(None))
    );
    assert_eq!(
        answer(
            &download("key"),
            Ok(made_up!("refused-cannot-run").to_vec())
        ),
        Answer::Refused(Refusal::CantRun)
    );
}

#[test]
fn each_request_names_its_operation_and_nothing_more() {
    let body = |op, params: Value| -> Value {
        let (_, _, body) = crate::wire::request(op, &params);
        serde_json::from_slice(&body).unwrap()
    };
    for (write, method, params) in [
        (
            download("key"),
            "models.download",
            json!({ "catalog_id": QWEN, "request_key": "key" }),
        ),
        (
            Write::Stop { job: JOB.into() },
            "models.download.cancel",
            json!({ "job_id": JOB }),
        ),
        (
            Write::Remove,
            "models.remove",
            json!({ "catalog_id": QWEN }),
        ),
    ] {
        assert_eq!(write.op().module(), MODULE_ID);
        assert_eq!(
            body(write.op(), write.params(QWEN)),
            json!({ "method": method, "params": params })
        );
    }
}

#[test]
fn one_press_starts_one_download_and_its_end_shows_as_installed() {
    let mut kept = Kept::new();
    assert_eq!(kept.press("one"), Some(download("one")));
    assert_eq!(kept.press("two"), None, "a second press before the answer");
    kept.models.answered(QWEN, Answer::Job(status(QUEUED)));
    assert_eq!(kept.press("two"), None, "a press while it runs");
    assert!(kept.job(Followed::Stands(status(DOWNLOADING))));
    assert!(kept.job(Followed::Stands(status(VERIFYING))));
    let committed = Status {
        job: JOB.into(),
        state: JobState::Committed,
    };
    assert!(kept.job(Followed::Stands(committed)));
    assert_eq!(kept.state(), None);
    assert!(
        kept.models.model(QWEN).unwrap().installed(),
        "before the list is read again"
    );
    assert!(matches!(kept.reads()[..], [Ask::List(_)]));
}

/// The engine starts no second download for a key it has seen, so the key goes
/// again until the download it named is known.
#[test]
fn a_lost_answer_keeps_the_key_until_the_job_is_known() {
    let mut kept = Kept::new();
    kept.press("one");
    kept.models.answered(QWEN, Answer::Lost);
    assert!(
        kept.models.sending(QWEN).is_some(),
        "nothing is said before it is known"
    );
    kept.list(Ok(list()));
    assert!(matches!(
        kept.models.trouble(QWEN),
        Some((Write::Download { .. }, Trouble::NothingCame))
    ));
    assert_eq!(kept.press("two"), Some(download("one")));
    kept.models.answered(QWEN, Answer::Lost);
    kept.list(Err(Unread));
    assert!(matches!(
        kept.models.trouble(QWEN),
        Some((_, Trouble::NobodyKnows))
    ));
    assert_eq!(kept.press("three"), Some(download("one")));
    kept.models.answered(QWEN, Answer::Job(status(QUEUED)));
    kept.job(Followed::Stands(status(NETWORK)));
    // That download is over, so the next one is another.
    assert_eq!(kept.press("four"), Some(download("four")));
}

#[test]
fn a_lost_answer_whose_download_runs_is_found_in_the_list() {
    let mut kept = Kept::new();
    kept.press("one");
    kept.models.answered(QWEN, Answer::Lost);
    kept.list(Ok(list_with(QWEN, |row| {
        row["download_job_id"] = JOB.into();
    })));
    assert_eq!(kept.models.sending(QWEN), None);
    assert_eq!(kept.models.trouble(QWEN), None);
    assert_eq!(kept.state(), Some(JobState::Queued));
    assert_eq!(kept.press("two"), None, "it runs");
}

#[test]
fn a_download_started_elsewhere_is_followed() {
    let mut kept = Kept::new();
    kept.models.look();
    assert!(kept.list(Ok(list_with(QWEN, |row| {
        row["download_job_id"] = JOB.into();
    }))));
    assert_eq!(
        kept.reads(),
        [Ask::Job {
            id: QWEN.into(),
            job: JOB.into()
        }]
    );
    kept.job(Followed::Stands(status(DOWNLOADING)));
    assert!(matches!(kept.state(), Some(JobState::Downloading(_))));
}

#[test]
fn a_download_is_read_once_a_second_and_only_in_sight() {
    let mut kept = Kept::new();
    kept.models = Models::shown(list()).with_job(QWEN, status(DOWNLOADING));
    assert_eq!(kept.models.next_reads(false, kept.now), []);
    assert_eq!(kept.models.due_in(false, kept.now), None);
    assert_eq!(kept.reads().len(), 1);
    assert_eq!(kept.reads(), [], "one at a time");
    kept.job(Followed::Stands(status(DOWNLOADING)));
    assert_eq!(kept.reads(), []);
    assert_eq!(kept.models.due_in(true, kept.now), Some(FOLLOW));
    kept.now += FOLLOW;
    assert_eq!(kept.reads().len(), 1);
    // A read that brought nothing is no end: it is asked again.
    assert!(!kept.job(Followed::Unread));
    assert!(matches!(kept.state(), Some(JobState::Downloading(_))));
    // Opened again, it is read at once.
    assert_eq!(kept.reads(), []);
    kept.models.look();
    assert!(
        kept.reads()
            .iter()
            .any(|ask| matches!(ask, Ask::Job { .. }))
    );
    kept.job(Followed::Stands(status(NETWORK)));
    kept.now += FOLLOW;
    assert_eq!(kept.models.due_in(true, kept.now), None, "nothing runs");
}

#[test]
fn a_failed_download_keeps_how_far_it_was() {
    let mut kept = Kept::new();
    kept.models = Models::shown(list()).with_job(QWEN, status(DOWNLOADING));
    kept.job(Followed::Stands(status(NETWORK)));
    let job = kept.models.job(QWEN).unwrap();
    assert_eq!(job.state, JobState::Failed(Failure::Interrupted));
    assert_eq!(job.got.unwrap().done, 2_100_000_000);
    // Opening the dialog afresh doesn't put a failure away that nobody saw.
    kept.models.put_away();
    assert!(kept.models.job(QWEN).is_some());
}

#[test]
fn stop_names_the_job_and_a_late_read_revives_nothing() {
    let mut kept = Kept::new();
    kept.models = Models::shown(list()).with_job(QWEN, status(DOWNLOADING));
    assert_eq!(kept.reads().len(), 1);
    assert_eq!(
        kept.models.stop(QWEN),
        Some(Write::Stop { job: JOB.into() })
    );
    assert_eq!(kept.models.stop(QWEN), None);
    kept.models.answered(QWEN, Answer::Job(status(CANCELLED)));
    assert_eq!(kept.state(), Some(JobState::Cancelled));
    assert!(!kept.job(Followed::Stands(status(DOWNLOADING))));
    assert_eq!(kept.state(), Some(JobState::Cancelled));
    kept.models.put_away();
    assert_eq!(kept.state(), None, "stopped as asked: nothing to tell");
}

#[test]
fn a_lost_stop_is_settled_by_how_the_download_stands() {
    let stopping = || {
        let mut kept = Kept::new();
        kept.models = Models::shown(list()).with_job(QWEN, status(DOWNLOADING));
        kept.models.stop(QWEN);
        kept.models.answered(QWEN, Answer::Lost);
        kept.reads();
        kept
    };
    let mut kept = stopping();
    kept.job(Followed::Stands(status(DOWNLOADING)));
    assert!(matches!(
        kept.models.trouble(QWEN),
        Some((Write::Stop { .. }, Trouble::NothingCame))
    ));
    // It turns out to have been stopped after all.
    kept.job(Followed::Stands(status(CANCELLED)));
    assert_eq!(kept.models.trouble(QWEN), None);
    let mut kept = stopping();
    kept.job(Followed::Stands(status(CANCELLED)));
    assert_eq!(kept.models.trouble(QWEN), None);
    assert_eq!(kept.models.sending(QWEN), None);
}

/// The read of a download can tell that it ended before the answer to Stop
/// comes. If that answer is lost then, no later read would settle it, and the
/// model could never be downloaded again.
#[test]
fn a_stop_is_over_once_its_download_is() {
    for end in [
        Followed::Stands(status(CANCELLED)),
        Followed::Stands(status(NETWORK)),
        Followed::Unknown,
    ] {
        let mut kept = Kept::new();
        kept.models = Models::shown(list()).with_job(QWEN, status(DOWNLOADING));
        kept.models.stop(QWEN);
        kept.job(end);
        assert_eq!(kept.models.sending(QWEN), None);
        kept.models.answered(QWEN, Answer::Lost);
        assert_eq!(kept.models.sending(QWEN), None);
        assert_eq!(kept.models.trouble(QWEN), None);
        assert_eq!(kept.press("next"), Some(download("next")));
    }
}

#[test]
fn a_forgotten_download_is_dropped_and_the_list_read_again() {
    let mut kept = Kept::new();
    kept.models = Models::shown(list()).with_job(QWEN, status(DOWNLOADING));
    kept.reads();
    assert!(kept.job(Followed::Unknown));
    assert_eq!(kept.state(), None);
    assert!(matches!(kept.reads()[..], [Ask::List(_)]));
}

#[test]
fn removing_goes_once_and_an_old_list_brings_nothing_back() {
    let mut kept = Kept::new();
    assert_eq!(kept.models.remove(QWEN), None, "it isn't installed");
    kept.models = Models::shown(installed(QWEN));
    kept.models.look();
    let [Ask::List(before)] = kept.reads()[..] else {
        panic!("the list is due");
    };
    assert_eq!(kept.models.remove(QWEN), Some(Write::Remove));
    assert_eq!(kept.models.remove(QWEN), None);
    kept.models.answered(QWEN, Answer::Removed);
    assert!(!kept.models.model(QWEN).unwrap().on_disk());
    assert!(!kept.models.list_answered(before, Ok(installed(QWEN))));
    assert!(!kept.models.model(QWEN).unwrap().on_disk());
    kept.list(Ok(list()));

    kept.models = Models::shown(installed(QWEN));
    kept.models.remove(QWEN);
    kept.models.answered(QWEN, Answer::Lost);
    kept.list(Ok(installed(QWEN)));
    assert!(matches!(
        kept.models.trouble(QWEN),
        Some((Write::Remove, Trouble::NothingCame))
    ));
}

#[test]
fn a_write_that_never_left_says_so() {
    let mut kept = Kept::new();
    let write = kept.press("one").unwrap();
    let answer = answer(&write, Err(crate::wire::no_link()));
    assert!(matches!(&answer, Answer::NotSent(words) if !words.contains(MODULE_ID)));
    kept.models.answered(QWEN, answer);
    assert!(matches!(
        kept.models.trouble(QWEN),
        Some((_, Trouble::NotSent(_)))
    ));
}

#[test]
fn a_first_list_says_that_it_waits_only_once_it_takes_long() {
    let start = Instant::now();
    let mut models = Models::default();
    models.look();
    let [Ask::List(ticket)] = models.next_reads(true, start)[..] else {
        panic!("the list is due");
    };
    assert_eq!(models.due_in(true, start), Some(SLOW));
    assert!(!models.grew_slow(start + SLOW - Duration::from_millis(1)));
    assert!(models.grew_slow(start + SLOW));
    assert!(!models.grew_slow(start + SLOW), "once");
    assert_eq!(models.due_in(true, start + SLOW), None);
    assert!(models.list_answered(ticket, Err(Unread)));
    assert!(models.unread() && !models.slow());
    // Asked again, it waits as at first and doesn't keep saying that it failed.
    models.look_again();
    assert!(!models.unread());
    let [Ask::List(ticket)] = models.next_reads(true, start + SLOW)[..] else {
        panic!("the list is due");
    };
    assert!(models.list_answered(ticket, Ok(list())));
    // A later read that fails keeps the list, and its failure is no news.
    models.look_again();
    let [Ask::List(ticket)] = models.next_reads(true, start + SLOW)[..] else {
        panic!("the list is due");
    };
    models.list_answered(ticket, Err(Unread));
    assert_eq!(models.rows().unwrap().len(), 2);
}
