//! Who would get a job, asked by each window on its own.

use super::*;
use crate::source::routing_page::jobs::REST;

const ATHENA: &str = "prefrontal.athena";

/// A job on the Simulation tab. At 70 it is the sample's.
fn job(iq: u32) -> Job {
    Job::Simulated {
        task: DELEGATED.into(),
        iq: iq.into(),
        eq: Number::from(20),
        out_of_quota: Vec::new(),
    }
}

/// `window` shows who would get `job`.
fn shows(s: &mut App, window: WindowId, job: Job) {
    let job = Some(job);
    look(
        s,
        window,
        Some(Sight {
            order: None,
            job,
            tab: None,
        }),
    );
}

/// The jobs asked for, each by its window and number with its whole body.
/// Nothing else is.
#[track_caller]
fn asked(requests: Vec<Request>) -> Vec<(WindowId, u64, Value)> {
    let jobs = requests.into_iter().map(|request| match request {
        Request::Simulation {
            window,
            number,
            query,
        } => (window, number, body(&query)),
        other => panic!("expected a job, not {other:?}"),
    });
    jobs.collect()
}

#[track_caller]
fn one_asked(requests: Vec<Request>) -> (u64, Value) {
    let mut jobs = asked(requests);
    assert_eq!(jobs.len(), 1, "{jobs:?}");
    let (_, number, body) = jobs.remove(0);
    (number, body)
}

fn answered(s: &mut App, window: WindowId, number: u64, reply: Result<Value, Failure>) {
    let reply = reply.and_then(|reply| simulation_reply(reply.to_string().as_bytes()));
    let reply = Box::new(reply);
    take(
        &mut s.data,
        Answer::Simulated {
            window,
            number,
            reply,
        },
    );
}

fn good(s: &mut App, window: WindowId, number: u64) {
    answered(s, window, number, Ok(sample(SIMULATE)));
}

fn tried(s: &App, window: WindowId) -> Tried<'_> {
    s.data.routing_page.tried(window).unwrap()
}

/// The job of the answer on the screen.
fn shown(s: &App, window: WindowId) -> Option<&Job> {
    tried(s, window).reply.map(|(job, _)| job)
}

/// The page with the sample's job asked for, by its number.
fn asking() -> (App, WindowId, u64) {
    let (mut s, window) = opened();
    shows(&mut s, window, job(70));
    let (number, _) = one_asked(sent(&mut s));
    (s, window, number)
}

/// The same with its answer on the screen.
fn settled() -> (App, WindowId) {
    let (mut s, window, number) = asking();
    good(&mut s, window, number);
    assert_eq!(sent(&mut s), []);
    assert_eq!(shown(&s, window), Some(&job(70)));
    (s, window)
}

#[test]
fn a_job_is_asked_for_with_the_pages_draft_and_exactly_its_values() {
    let (mut s, window) = opened();
    shows(&mut s, window, job(70));
    let (number, query) = one_asked(sent(&mut s));
    let request = include_str!("../../../../fixtures/route-settings-draft-3/simulate.request.json");
    assert_eq!(query, sample(request)["params"]);
    good(&mut s, window, number);

    let pretended = Job::Simulated {
        task: DELEGATED.into(),
        iq: Number::from(90),
        eq: Number::from(20),
        out_of_quota: vec!["anthropic".into()],
    };
    shows(&mut s, window, pretended);
    let (_, query) = one_asked(sent(&mut s));
    let request = include_str!(
        "../../../../fixtures/route-settings-draft-3/simulate-out-of-quota.request.json"
    );
    assert_eq!(query, sample(request)["params"]);

    let (mut s, window) = drafted();
    shows(&mut s, window, job(70));
    let (_, query) = one_asked(sent(&mut s));
    assert_eq!(query["edits"], sample(PAGE_CHANGE)["edits"]);
}

/// The slider moves on while a request is out: only its last value is asked
/// for next, once it stands still, and the answer to the first one never
/// shows.
#[test]
fn the_newest_values_win_and_one_request_is_out_at_a_time() {
    let (mut s, window, first) = asking();
    for iq in [75, 80] {
        shows(&mut s, window, job(iq));
        assert_eq!(sent(&mut s), []);
    }
    good(&mut s, window, first);
    assert_eq!(tried(&s, window).reply, None);
    assert_eq!(sent(&mut s), [], "it moved a moment ago");
    pass(&mut s, REST / 2);
    shows(&mut s, window, job(78));
    assert_eq!(sent(&mut s), []);
    shows(&mut s, window, job(80));
    assert_eq!(sent(&mut s), []);
    pass(&mut s, REST / 2);
    assert_eq!(sent(&mut s), [], "still being moved");
    let page = &s.data.routing_page;
    assert_eq!(page.jobs_in(page.now.unwrap()), Some(REST / 2));
    rested(&mut s);
    let (second, query) = one_asked(sent(&mut s));
    assert_eq!(query["iq"], json!(80));
    good(&mut s, window, second);
    assert_eq!(shown(&s, window), Some(&job(80)));
    assert!(tried(&s, window).current);

    // The last answer stays while a newer one comes, and beside a failure.
    shows(&mut s, window, job(85));
    let (third, _) = one_asked(sent(&mut s));
    assert_eq!(shown(&s, window), Some(&job(80)));
    assert!(!tried(&s, window).current);
    answered(&mut s, window, third, Err(Failure::Unreachable));
    assert_eq!(shown(&s, window), Some(&job(80)));
    assert!(tried(&s, window).failed && !tried(&s, window).off);
    later(&mut s, 30);
    assert_eq!(sent(&mut s), [], "a failure is asked again only by a press");
    presses::try_job_again(&mut s, window);
    let (fourth, query) = one_asked(calls(&mut s));
    assert_eq!(query["iq"], json!(85));
    good(&mut s, window, fourth);
    assert_eq!(shown(&s, window), Some(&job(85)));
    assert!(!tried(&s, window).failed);
}

#[test]
fn two_windows_ask_apart() {
    let (mut s, window, first) = asking();
    let other = another_window(&mut s);
    shows(&mut s, other, job(90));
    // The page is read again as it comes into sight there too.
    let mut requests = sent(&mut s);
    let (id, _) = page_asked(vec![requests.remove(0)]);
    answer_page(&mut s, id, &sample(PAGE));
    let jobs = asked(requests);
    let [(asks, second, query)] = &jobs[..] else {
        panic!("one job, not {jobs:?}");
    };
    assert_eq!((*asks, &query["iq"]), (other, &json!(90)));

    // An answer counts only in the window that asked.
    good(&mut s, other, first);
    good(&mut s, window, *second);
    assert_eq!(tried(&s, window).reply, None);
    assert_eq!(tried(&s, other).reply, None);
    good(&mut s, window, first);
    assert_eq!(shown(&s, window), Some(&job(70)));
    assert_eq!(tried(&s, other).reply, None);
    good(&mut s, other, *second);
    assert_eq!(shown(&s, other), Some(&job(90)));
    assert_eq!(sent(&mut s), []);
}

/// The box on a task's own page asks at the judgment the task's jobs
/// normally need. The same values in the other place are another question.
#[test]
fn an_answer_counts_only_in_the_place_it_was_asked_from() {
    let mut page = sample(PAGE);
    let tasks = page["tasks"].as_array_mut().unwrap();
    let delegated = tasks.iter_mut().find(|task| task["id"] == DELEGATED);
    delegated.unwrap()["typical_eq"] = json!(20);
    let mut s = served();
    let window = open(&mut s, &page);
    let boxed = || Job::Tried {
        task: DELEGATED.into(),
        iq: Number::from(70),
    };
    shows(&mut s, window, job(70));
    let (on_tab, first) = one_asked(sent(&mut s));
    shows(&mut s, window, boxed());
    good(&mut s, window, on_tab);
    assert_eq!(tried(&s, window).reply, None);
    let (in_box, second) = one_asked(sent(&mut s));
    assert_eq!(first, second);
    good(&mut s, window, in_box);
    assert_eq!(shown(&s, window), Some(&boxed()));
    shows(&mut s, window, job(70));
    travel(&mut s);
    assert_eq!(tried(&s, window).reply, None);
}

#[test]
fn nothing_is_asked_where_the_difficulty_or_the_judgment_is_no_question() {
    let (mut s, window) = opened();
    // The sample doesn't say how much judgment the task's jobs need.
    let boxed = Job::Tried {
        task: DELEGATED.into(),
        iq: Number::from(70),
    };
    let reviewers = Job::Simulated {
        task: ATHENA.into(),
        iq: Number::from(70),
        eq: Number::from(20),
        out_of_quota: Vec::new(),
    };
    for job in [boxed, reviewers] {
        shows(&mut s, window, job);
        assert_eq!(sent(&mut s), []);
        assert_eq!(s.data.routing_page.tried(window), None);
    }
}

/// A change came back while the job was asked with the draft before it.
#[test]
fn an_answer_about_an_older_draft_is_asked_for_again() {
    let (mut s, window, first) = asking();
    assert!(presses::press(&mut s, window, &never(), By::Press));
    let (id, _) = page_asked(calls(&mut s));
    answer_page(&mut s, id, &sample(PAGE_CHANGE));
    assert_eq!(sent(&mut s), []);
    good(&mut s, window, first);
    assert_eq!(tried(&s, window).reply, None);
    let (second, query) = one_asked(sent(&mut s));
    assert_eq!(query["edits"], sample(PAGE_CHANGE)["edits"]);
    good(&mut s, window, second);
    assert!(tried(&s, window).current);
}

#[test]
fn other_settings_make_a_draft_stale_and_nothing_is_asked_until_discard() {
    let (mut s, window) = drafted();
    shows(&mut s, window, job(70));
    let (number, _) = one_asked(sent(&mut s));
    answered(&mut s, window, number, Err(changed_settings()));
    assert_eq!(draft(&s).off(), Some(Off::Stale));
    for iq in [75, 80] {
        shows(&mut s, window, job(iq));
        later(&mut s, 61);
        assert_eq!(sent(&mut s), []);
        assert!(tried(&s, window).off);
    }
    presses::discard(&mut s, window);
    let (id, query) = page_asked(calls(&mut s));
    assert_eq!(query, json!({}));
    assert_eq!(sent(&mut s), []);
    answer_page(&mut s, id, &with(PAGE, "/base", newer_base()));
    let (_, query) = one_asked(sent(&mut s));
    assert_eq!(query["base"], newer_base());
    assert_eq!((&query["edits"], &query["iq"]), (&json!([]), &json!(80)));
}

/// The draft was discarded while a job was asked about it, and the page is
/// still being read.
#[test]
fn an_answer_about_a_discarded_draft_doesnt_count() {
    let (mut s, window) = drafted();
    shows(&mut s, window, job(70));
    let (number, _) = one_asked(sent(&mut s));
    later(&mut s, 60);
    let (id, _) = page_asked(sent(&mut s));
    fail_page(&mut s, id, changed_settings());
    presses::discard(&mut s, window);
    let (id, _) = page_asked(calls(&mut s));
    good(&mut s, window, number);
    assert_eq!(tried(&s, window).reply, None);
    answer_page(&mut s, id, &sample(PAGE));
    let (_, query) = one_asked(sent(&mut s));
    assert_eq!(query["edits"], json!([]));
}

#[test]
fn without_a_draft_other_settings_make_one_read_for_every_window() {
    let (mut s, window, first) = asking();
    let other = another_window(&mut s);
    shows(&mut s, other, job(90));
    let mut requests = sent(&mut s);
    let (id, _) = page_asked(vec![requests.remove(0)]);
    answer_page(&mut s, id, &sample(PAGE));
    let second = asked(requests)[0].1;

    answered(&mut s, window, first, Err(changed_settings()));
    let (id, query) = page_asked(sent(&mut s));
    assert_eq!(query, json!({}));
    // The other window hears of it while the page is read already.
    answered(&mut s, other, second, Err(changed_settings()));
    shows(&mut s, window, job(75));
    assert_eq!(sent(&mut s), []);
    assert!(tried(&s, window).off);
    answer_page(&mut s, id, &with(PAGE, "/base", newer_base()));
    let jobs = asked(sent(&mut s));
    assert_eq!(jobs.len(), 2);
    assert!(jobs.iter().all(|(.., query)| query["base"] == newer_base()));
}

/// The page was read again and still rests on the settings the simulation
/// refuses. Reading it for ever would bring nothing else.
#[test]
fn a_read_that_brings_nothing_new_ends_as_a_failure() {
    let (mut s, window, number) = asking();
    answered(&mut s, window, number, Err(changed_settings()));
    let (id, _) = page_asked(sent(&mut s));
    answer_page(&mut s, id, &sample(PAGE));
    let (number, _) = one_asked(sent(&mut s));
    answered(&mut s, window, number, Err(changed_settings()));
    assert_eq!(sent(&mut s), []);
    assert!(tried(&s, window).failed);

    let models = || Ok(with(SIMULATE, "/catalog", newer_models()));
    let (mut s, window, number) = asking();
    answered(&mut s, window, number, models());
    let (id, _) = page_asked(sent(&mut s));
    answer_page(&mut s, id, &sample(PAGE));
    let (number, _) = one_asked(sent(&mut s));
    answered(&mut s, window, number, models());
    assert_eq!(sent(&mut s), []);
    assert!(tried(&s, window).failed);
}

#[test]
fn another_list_of_models_makes_one_refresh_due() {
    let (mut s, window) = settled();
    shows(&mut s, window, job(75));
    let (number, _) = one_asked(sent(&mut s));
    let newer = with(SIMULATE, "/catalog", newer_models());
    answered(&mut s, window, number, Ok(newer.clone()));
    let (id, query) = page_asked(sent(&mut s));
    assert_eq!(query, json!({}));
    shows(&mut s, window, job(80));
    assert_eq!(sent(&mut s), []);
    assert_eq!(shown(&s, window), Some(&job(70)), "the last answer stays");
    assert!(tried(&s, window).off);

    // While that read fails, the next one is a minute away.
    fail_page(&mut s, id, Failure::Unreachable);
    assert_eq!(sent(&mut s), []);
    later(&mut s, 60);
    let (id, _) = page_asked(sent(&mut s));
    answer_page(&mut s, id, &with(PAGE, "/catalog", newer_models()));
    let (number, query) = one_asked(sent(&mut s));
    assert_eq!(query["iq"], json!(80));
    answered(&mut s, window, number, Ok(newer));
    assert_eq!(shown(&s, window), Some(&job(80)));
    assert_eq!(sent(&mut s), []);
}

/// The reply to a change isn't the read that is waited for.
#[test]
fn the_reply_to_a_change_doesnt_end_the_wait_for_the_refresh() {
    let (mut s, window, number) = asking();
    assert!(presses::press(&mut s, window, &never(), By::Press));
    let (change, _) = page_asked(calls(&mut s));
    let newer = with(SIMULATE, "/catalog", newer_models());
    answered(&mut s, window, number, Ok(newer));
    assert_eq!(sent(&mut s), []);
    answer_page(&mut s, change, &sample(PAGE_CHANGE));
    let (refresh, query) = page_asked(sent(&mut s));
    assert_eq!(query, draft_of(&sample(PAGE_CHANGE)));
    answer_page(
        &mut s,
        refresh,
        &with(PAGE_CHANGE, "/catalog", newer_models()),
    );
    one_asked(sent(&mut s));
}

#[test]
fn nothing_is_asked_while_a_change_failed_or_routing_is_gone() {
    let (mut s, window) = settled();
    assert!(presses::press(&mut s, window, &never(), By::Press));
    let (id, _) = page_asked(calls(&mut s));
    fail_page(&mut s, id, Failure::Malformed(Malformed::NoChanges));
    shows(&mut s, window, job(75));
    assert_eq!(sent(&mut s), []);
    assert_eq!(shown(&s, window), Some(&job(70)));
    assert!(tried(&s, window).off);
    presses::try_again(&mut s, window, id);
    let (id, _) = page_asked(calls(&mut s));
    answer_page(&mut s, id, &sample(PAGE_CHANGE));
    let (number, query) = one_asked(sent(&mut s));
    assert_eq!(query["edits"], sample(PAGE_CHANGE)["edits"]);
    good(&mut s, window, number);

    s.data.apply_module_names(names(Vec::new()));
    shows(&mut s, window, job(80));
    assert_eq!(sent(&mut s), []);
    assert_eq!(shown(&s, window), Some(&job(75)));
    assert!(tried(&s, window).off);
    // Once routing is back the draft is asked for first.
    s.data.apply_module_names(names(vec![both()]));
    let (id, _) = page_asked(sent(&mut s));
    assert_eq!(sent(&mut s), []);
    answer_page(&mut s, id, &sample(PAGE_CHANGE));
    assert_eq!(one_asked(sent(&mut s)).1["iq"], json!(80));
}

#[test]
fn an_answer_over_the_old_connection_doesnt_count() {
    let (mut s, window, old) = asking();
    connection_reported(&mut s.data, ConnectionState::Dropped);
    connect(&mut s, 2);
    // The page that stands says which settings to ask about.
    let mut requests = sent(&mut s);
    let (id, _) = page_asked(vec![requests.remove(0)]);
    let (new, _) = one_asked(requests);
    good(&mut s, window, old);
    answer_page(&mut s, id, &sample(PAGE));
    assert_eq!(sent(&mut s), []);
    good(&mut s, window, old);
    assert_eq!(tried(&s, window).reply, None);
    good(&mut s, window, new);
    assert_eq!(shown(&s, window), Some(&job(70)));
}

/// The same job is asked about again over a new connection. The answer that
/// stood stays the one to the values shown, also when that read fails.
#[test]
fn an_answer_stands_while_a_new_connection_is_asked_again() {
    let (mut s, window, number) = asking();
    good(&mut s, window, number);
    let stands = |s: &App| {
        let tried = tried(s, window);
        tried.current && !tried.off && !tried.failed && tried.reply.is_some()
    };
    assert!(stands(&s));
    connection_reported(&mut s.data, ConnectionState::Dropped);
    assert_eq!(sent(&mut s), []);
    assert!(stands(&s), "the connection is gone");
    connect(&mut s, 2);
    let mut requests = sent(&mut s);
    let (id, _) = page_asked(vec![requests.remove(0)]);
    let (new, _) = one_asked(requests);
    assert!(stands(&s), "the page is read and the job asked about again");
    answer_page(&mut s, id, &sample(PAGE));
    assert_eq!(sent(&mut s), []);
    assert!(stands(&s), "the same page");
    answered(&mut s, window, new, Err(Failure::Unreachable));
    assert!(stands(&s), "that failed");
}

/// Routing never answers from other settings than the ones it is asked
/// about, so such an answer isn't one.
#[test]
fn an_answer_about_other_settings_is_a_failure() {
    let (mut s, window, number) = asking();
    let other = with(SIMULATE, "/base", newer_base());
    answered(&mut s, window, number, Ok(other));
    assert_eq!(sent(&mut s), []);
    assert!(tried(&s, window).failed);
}
