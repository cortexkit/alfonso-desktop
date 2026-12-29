use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::*;

mod screens;

fn recording(set: &str, name: &str) -> Vec<u8> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read(dir.join(set).join(name)).unwrap()
}

fn sample(name: &str) -> Vec<u8> {
    recording("budget-owner-v1.2", name)
}

const OWNER: &str = "budget-owner-v1.2";
const FLEET: &str = "budget-fleet-v1";
const DAY_ONE: &str = "status-day-one.reply.json";
const LOCAL: &str = "00000000000000000000000000000001";
const REMOTE: &str = "00000000000000000000000000000002";

/// A published sample with one change made to the reply inside its
/// envelope. The change lives only in the test: the sample's file stays as
/// it was published.
fn edited(set: &str, name: &str, change: impl FnOnce(&mut Value)) -> Vec<u8> {
    let mut reply: Value = serde_json::from_slice(&recording(set, name)).unwrap();
    change(&mut reply["result"]);
    serde_json::to_vec(&reply).unwrap()
}

/// Sets a member of an object, or takes it out when `value` is `None`.
fn put(object: &mut Value, member: &str, value: Option<&Value>) {
    let object = object.as_object_mut().unwrap();
    match value {
        Some(value) => {
            object.insert(member.into(), value.clone());
        }
        None => {
            object.remove(member);
        }
    }
}

#[test]
fn budget_owner_samples_are_the_tagged_bytes() {
    for (set, count, sum) in [
        (
            "budget-media-v1.2",
            20,
            "b5fe3ef2a8f0a228afc7abb7b5f2c804bf1c390a06bf8ba028427f96a9b3e837",
        ),
        (
            "budget-owner-v1.4",
            36,
            "51f9654b3e4040345289f10e2acf1516029c385bcf64b4e88c99410ce332de73",
        ),
        (
            "budget-fleet-v1.2",
            9,
            "09d6d0663d96eea8f11f889af01d41b9f06a651905eb5650666abbe6b81be5ab",
        ),
        (
            "budget-owner-v1.2",
            34,
            "73c9a8db18ead3b59406409a020db202b60f682d42306397cd48cf23d88a1bdf",
        ),
        (
            "budget-fleet-v1",
            9,
            "691de26534dbb389fd09f56f2e9fd32d1d44996e4b349d9579648205fa1f40d5",
        ),
        (
            "budget-fleet-v1.1",
            9,
            "3d41abe8ebc3222017688553e3b59c7cc1ae90efd922df348f8c803d8cefe1fd",
        ),
        (
            "settings-declaration-v1",
            3,
            "d3e4fcdf9292fcd3273f6e0782dd96257b203d59a3c2f21182a385c88bad4c23",
        ),
    ] {
        let manifest = String::from_utf8(recording(set, "SHA256SUMS")).unwrap();
        assert_eq!(hex::encode(Sha256::digest(&manifest)), sum, "{set}");
        assert_eq!(manifest.lines().count(), count, "{set}");
        for line in manifest.lines() {
            let (digest, name) = line.split_once("  ").unwrap();
            assert_eq!(
                hex::encode(Sha256::digest(recording(set, name))),
                digest,
                "{set}/{name}"
            );
        }
    }
}

#[test]
fn the_new_status_member_does_not_change_ordinary_or_paired_spending() {
    for (old, new, name) in [
        (OWNER, "budget-owner-v1.4", DAY_ONE),
        (OWNER, "budget-owner-v1.4", "status-crossed.reply.json"),
        (
            "budget-fleet-v1.1",
            "budget-fleet-v1.2",
            "status-in-period.reply.json",
        ),
        (
            "budget-fleet-v1.1",
            "budget-fleet-v1.2",
            "status-local.reply.json",
        ),
        (
            "budget-fleet-v1.1",
            "budget-fleet-v1.2",
            "status-limits-differ.reply.json",
        ),
        (
            "budget-fleet-v1.1",
            "budget-fleet-v1.2",
            "status-stale-rollover.reply.json",
        ),
    ] {
        let current = recording(new, name);
        let prior = recording(old, name);
        let mut reply: Value = serde_json::from_slice(&current).unwrap();
        assert_eq!(
            reply["result"].as_object_mut().unwrap().remove("media"),
            Some(json!([])),
            "{name}"
        );
        assert_eq!(
            reply,
            serde_json::from_slice::<Value>(&prior).unwrap(),
            "{name}"
        );
        let (before, before_notes) = status_reply(&prior).unwrap();
        let (after, after_notes) = status_reply(&current).unwrap();
        assert_eq!(before_notes, after_notes, "{name}");
        assert_eq!(before.fleet, after.fleet, "{name}");
        assert_eq!(before.overall, after.overall, "{name}");
        assert_eq!(before.alfonso, after.alfonso, "{name}");
        assert_eq!(before.project, after.project, "{name}");
        assert_eq!(before.sign_in, after.sign_in, "{name}");
    }
    // The media examples are operation bodies, unlike the complete
    // request/reply envelopes above. Wrap them as the daemon does.
    for (name, rules, held) in [
        ("default-ask.status.reply.json", 0, 0),
        ("rule-ask.status.reply.json", 1, 0),
        ("status.reply.json", 6, 1_680_000_000),
    ] {
        let body: Value = serde_json::from_slice(&recording("budget-media-v1.2", name)).unwrap();
        assert_eq!(body["media"].as_array().unwrap().len(), rules, "{name}");
        let bytes = serde_json::to_vec(&json!({"result":body})).unwrap();
        let (status, notes) = status_reply(&bytes).unwrap();
        assert!(notes.is_empty(), "{name}: {notes:?}");
        assert_eq!(status.overall.day.unwrap().held_nanos, held, "{name}");
    }
}

#[test]
fn fleet_totals_already_count_each_computer_in_the_periods_it_reported() {
    for (name, day, month) in [
        ("local", 7, 7),
        ("in-period", 11, 11),
        ("limits-differ", 11, 11),
        // Yesterday's record no longer counts today, but still counts this month.
        ("stale-rollover", 0, 9),
    ] {
        let bytes = recording("budget-fleet-v1", &format!("status-{name}.reply.json"));
        let (status, unreadable) = status_reply(&bytes).unwrap();
        assert!(unreadable.is_empty(), "{name}: {unreadable:?}");
        for (period, dollars) in [(&status.overall.day, day), (&status.overall.month, month)] {
            let period = period.as_ref().unwrap();
            assert_eq!(period.counted_nanos(), dollars * 1_000_000_000u64, "{name}");
        }
    }
}

#[test]
fn budget_allowance_status_counts_only_the_paid_usage_already_reported() {
    let exchange: Value =
        serde_json::from_slice(&recording("budget-allowance-v1", "exchanges.json")).unwrap();
    let bytes = serde_json::to_vec(&exchange["status"]["reply"]).unwrap();
    let (status, unreadable) = status_reply(&bytes).unwrap();
    assert!(unreadable.is_empty());
    assert!(status.skipped.is_empty());
    let sign_ins = status.sign_in.unwrap();
    assert_eq!(sign_ins.len(), 1);
    let month = &sign_ins["apikey:tavily:search"].month;
    // Four requests used a three-request allowance. The Spending Tracker
    // already counted just the $1 billed after the free requests.
    assert_eq!(month.limit_nanos, Some(1_000_000_000));
    assert_eq!(month.priced_nanos, 1_000_000_000);
    assert_eq!(month.counted_nanos(), 1_000_000_000);
    assert!(month.reached);
    assert_eq!(status.overall.month.unwrap().counted_nanos(), 1_000_000_000);
}

fn body(op: Op, params: &impl Serialize) -> Value {
    let (_, _, body) = request(op, params);
    serde_json::from_slice(&body).unwrap()
}

#[test]
fn spend_limit_requests_are_the_samples() {
    for (op, name) in [
        (Op::SpendLimitsStatus, "status-crossed.request.json"),
        (Op::SpendLimitsSubscribe, "subscribe.request.json"),
    ] {
        let expected: Value = serde_json::from_slice(&sample(name)).unwrap();
        assert_eq!(body(op, &serde_json::json!({})), expected, "{name}");
        assert_eq!(op.module(), "astrocyte");
    }
    let expected: Value = serde_json::from_slice(&sample("events.request.json")).unwrap();
    let params = EventsParams {
        after: Some("c0"),
        limit: 10,
    };
    assert_eq!(body(Op::SpendLimitsEvents, &params), expected);
    // The first read names no cursor, and so starts at the oldest event kept.
    let first = body(
        Op::SpendLimitsEvents,
        &EventsParams {
            after: None,
            limit: EVENTS_PAGE,
        },
    );
    assert_eq!(first["params"], serde_json::json!({"limit": 1000}));
}

#[test]
fn status_reads_every_scope_and_keeps_absent_limits_absent() {
    let (status, unreadable) = status_reply(&sample("status-day-one.reply.json")).unwrap();
    assert!(unreadable.is_empty());
    assert_eq!(status.revision, 1_767_268_801_000);
    assert_eq!(status.time_zone.as_deref(), Some("UTC"));
    assert_eq!(status.at_limit, AtLimit::Refuse);
    let day = status.overall.day.as_ref().unwrap();
    assert_eq!(day.limit_nanos, Some(10_000_000_000));
    assert_eq!(day.counted_nanos(), 7_000_000_000);
    assert_eq!(day.resets_at_ms, Some(1_767_312_000_000));
    assert_eq!(status.alfonso_default.day_nanos, Some(20_000_000_000));
    assert_eq!(status.alfonso_default.month_nanos, None);
    let alfonso = &status.alfonso.as_ref().unwrap()["example-alfonso"];
    assert_eq!(alfonso.day.source.as_deref(), Some("default"));
    assert_eq!(alfonso.month.source.as_deref(), Some("override"));
    // A project with no limit set has none, not a limit of zero.
    let project = &status.project.as_ref().unwrap()["example-project"];
    assert_eq!(project.day.limit_nanos, None);
    let sign_in = &status.sign_in.as_ref().unwrap()["example-sign-in"];
    assert_eq!(sign_in.month.limit_nanos, None);
    assert_eq!(status.unpriced_calls, 0);
}

#[test]
fn status_takes_reached_as_sent_even_with_room_left() {
    let (status, _) = status_reply(&sample("status-crossed.reply.json")).unwrap();
    assert_eq!(status.at_limit, AtLimit::Card);
    let day = status.overall.day.as_ref().unwrap();
    // Only $9 is counted against the $11 limit, yet a job that would have
    // crossed it was turned away, so the limit reads as reached.
    assert!(day.counted_nanos() < day.limit_nanos.unwrap());
    assert!(day.reached);
    assert!(!status.overall.month.as_ref().unwrap().reached);
}

#[test]
fn status_leaves_out_a_row_it_cannot_read_and_shows_the_rest() {
    let mut reply: Value = serde_json::from_slice(&sample("status-day-one.reply.json")).unwrap();
    reply["result"]["project"]["broken"] = serde_json::json!({"day": 3});
    let (status, unreadable) = status_reply(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert_eq!(unreadable.len(), 1);
    let project = status.project.as_ref().unwrap();
    assert!(project.contains_key("example-project"));
    assert!(!project.contains_key("broken"));
    assert!(status.skipped.project.contains("broken"));
    // A reply that isn't wrapped as the Spending Tracker wraps it is refused,
    // not guessed at.
    let bare = serde_json::to_vec(&reply["result"]).unwrap();
    assert!(status_reply(&bare).is_err());
}

#[test]
fn events_read_each_crossing_with_its_limit() {
    let (events, through, unreadable) = events_reply(&sample("events.reply.json")).unwrap();
    assert!(unreadable.is_empty());
    assert_eq!(through, "c2");
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].decision, "refuse");
    assert_eq!(events[0].limit.scope, "overall");
    assert_eq!(events[0].limit.id, None);
    assert_eq!(events[0].limit.limit_nanos, 10_000_000_000);
    assert_eq!(events[0].card_id, None);
    assert_eq!(events[1].decision, "pending");
    assert_eq!(events[1].card_id.as_deref(), Some("example-card"));
    assert_eq!(events[1].agent_id.as_deref(), Some("example-alfonso"));
    assert_eq!(events[1].project_id.as_deref(), Some("example-project"));
}

#[test]
fn a_full_page_with_a_skipped_crossing_reads_on_only_if_it_advanced() {
    let (events, _, _) = events_reply(&sample("events.reply.json")).unwrap();
    let mut cursor = None;
    let skipped = EVENTS_PAGE as usize - events.len();
    assert!(advance(&mut cursor, &events, skipped));
    assert_eq!(cursor.as_deref(), Some("c2"));
    assert!(!advance(&mut cursor, &events, skipped));
    assert!(!advance(&mut cursor, &[], EVENTS_PAGE as usize));
    assert_eq!(cursor.as_deref(), Some("c2"));
}

#[test]
fn the_watch_reads_its_bare_notice() {
    assert_eq!(
        notice(&sample("subscribe.notice.json")).unwrap(),
        Notice {
            status_revision: 1_767_268_807_000,
            events_cursor: "c2".into(),
        }
    );
}

#[test]
fn an_older_spending_tracker_reads_as_too_old_and_a_missing_one_as_not_running() {
    let refusal = |code: &str| {
        CallError::Module(subc_protocol::ErrorBody {
            code: code.into(),
            message: String::new(),
            detail: None,
        })
    };
    assert_eq!(unread(&refusal("unknown_method")), Unread::TooOld);
    assert_eq!(unread(&refusal("module_warming")), Unread::NotRunning);
    assert!(matches!(unread(&refusal("forbidden")), Unread::Refused(_)));
}

fn read_of(revision: u64, events: Vec<Event>) -> Read {
    let (mut status, _) = status_reply(&sample("status-day-one.reply.json")).unwrap();
    status.revision = revision;
    let cursor = events.last().map(|event| event.cursor.clone());
    Read {
        status,
        events,
        cursor,
        unreadable: Vec::new(),
    }
}

#[test]
fn only_a_successful_read_can_attach_names_to_a_new_connection() {
    let mut held = Held::default();
    let same = || Ok(read_of(1, Vec::new()));
    assert!(held.take_on(7, same()));
    assert!(held.read_on(7).is_some());
    assert!(!held.take_on(7, same()));
    assert!(!held.take_on(8, Err(Unread::Refused("busy".into()))));
    assert!(held.read_on(7).is_some());
    assert!(held.read_on(8).is_none());
    assert!(held.take_on(8, same()));
    assert!(held.read_on(8).is_some());
    assert!(held.read_on(7).is_none());
    assert!(held.take(same()));
    assert!(held.read.is_some());
    assert!(held.read_on(8).is_none());
    assert!(!held.take_on(0, same()));
    assert!(held.read_on(0).is_none());
}

#[test]
fn the_page_reads_at_first_sight_and_again_on_each_new_notice() {
    let start = std::time::Instant::now();
    let mut held = Held::default();
    assert_eq!(held.due(start), Some(Duration::ZERO));
    assert_eq!(held.begin(start), Some(None));
    // One read at a time.
    assert_eq!(held.due(start), None);
    assert_eq!(held.begin(start), None);
    let (events, _, _) = events_reply(&sample("events.reply.json")).unwrap();
    assert!(held.take(Ok(read_of(1, events.clone()))));
    assert!(
        !held.take(Ok(read_of(1, events))),
        "a duplicate changes nothing"
    );
    assert_eq!(held.events.len(), 2);
    held.apply_watch(WatchEvent::Attached);
    assert_eq!(held.due(start), None, "nothing new to read");
    // A notice that names a newer revision is read; its events are read on
    // from the last one read.
    held.apply_watch(WatchEvent::Notice(Notice {
        status_revision: 2,
        events_cursor: "c2".into(),
    }));
    assert_eq!(held.begin(start), Some(Some("c2".into())));
    assert!(!held.take(Ok(read_of(1, Vec::new()))));
    assert_eq!(held.due(start), None);
    // While the watch is down the page still reads now and then.
    held.apply_watch(WatchEvent::Down(Some("refused".into())));
    assert_eq!(held.due(start), Some(BACKSTOP));
    assert_eq!(held.due(start + BACKSTOP), Some(Duration::ZERO));
}

#[test]
fn a_retained_status_does_not_cancel_the_retry_on_a_quiet_watch() {
    let start = std::time::Instant::now();
    let mut held = Held::default();
    held.apply_watch(WatchEvent::Attached);
    assert_eq!(held.begin(start), Some(None));
    assert!(held.take(Ok(read_of(1, Vec::new()))));
    held.apply_watch(WatchEvent::Notice(Notice {
        status_revision: 2,
        events_cursor: "c0".into(),
    }));
    assert_eq!(held.begin(start), Some(None));
    assert!(!held.take(Err(Unread::Refused("busy".into()))));
    let retry = super::super::retry_wait(1);
    assert_eq!(held.due(start), Some(retry));
    assert_eq!(held.begin(start + retry), Some(None));
    assert!(held.take(Ok(read_of(2, Vec::new()))));
    assert_eq!(held.due(start + retry), None);
}

/// A read asked for while another is on its way starts once that one has
/// answered, since its answer may be older than what called for it.
#[test]
fn a_change_made_here_is_read_at_once_and_once() {
    let start = std::time::Instant::now();
    let mut held = Held::default();
    held.apply_watch(WatchEvent::Attached);
    held.begin(start);
    held.take(Ok(read_of(1, Vec::new())));
    assert_eq!(held.due(start), None, "a quiet watch");
    held.read_again();
    assert_eq!(held.due(start), Some(Duration::ZERO));
    assert!(held.begin(start).is_some());
    held.read_again();
    assert_eq!(held.due(start), None, "one read at a time");
    held.take(Ok(read_of(1, Vec::new())));
    assert!(held.begin(start).is_some(), "read again after the change");
    held.take(Ok(read_of(1, Vec::new())));
    assert_eq!(held.due(start), None, "and not again");
}

#[test]
fn a_failed_read_waits_and_keeps_good_amounts_through_a_passing_refusal() {
    let start = std::time::Instant::now();
    let mut held = Held::default();
    held.begin(start);
    assert!(held.take(Ok(read_of(1, Vec::new()))));
    held.apply_watch(WatchEvent::Notice(Notice {
        status_revision: 2,
        events_cursor: "c0".into(),
    }));
    held.begin(start);
    assert!(!held.take(Err(Unread::Refused("busy".into()))));
    assert!(matches!(held.read, Some(Ok(_))));
    held.apply_watch(WatchEvent::Notice(Notice {
        status_revision: 3,
        events_cursor: "c0".into(),
    }));
    assert_eq!(held.begin(start), None, "a notice cannot bypass backoff");
    let retry = start + super::super::retry_wait(1);
    assert_eq!(held.begin(retry), Some(None));
    // A Spending Tracker that stopped can't stand behind the amounts.
    assert!(held.take(Err(Unread::NotRunning)));
    assert_eq!(held.read, Some(Err(Unread::NotRunning)));
    assert_eq!(held.due(retry), Some(super::super::retry_wait(2)));
}

#[test]
fn an_ended_period_is_read_once_at_once_then_on_the_backstop_until_fresh() {
    const DAY_ENDS: i64 = 1_000;
    const MONTH_ENDS: i64 = 5_000;
    let start = std::time::Instant::now();
    let mut held = Held::default();
    held.apply_watch(WatchEvent::Attached);
    assert_eq!(held.begin_after(start, None), Some(None));
    assert!(held.take(Ok(read_of(1, Vec::new()))));
    assert_eq!(held.due_after(start, None), None, "a quiet watch");
    // The day ends: the tracker sends no notice, so the page reads once.
    assert_eq!(held.due_after(start, Some(DAY_ENDS)), Some(Duration::ZERO));
    assert_eq!(held.begin_after(start, Some(DAY_ENDS)), Some(None));
    assert_eq!(held.due_after(start, Some(DAY_ENDS)), None, "on its way");
    // The same ended day comes back: no loop, only the backstop.
    assert!(!held.take(Ok(read_of(1, Vec::new()))));
    assert_eq!(held.due_after(start, Some(DAY_ENDS)), Some(BACKSTOP));
    assert_eq!(held.begin_after(start, Some(DAY_ENDS)), None);
    let later = start + BACKSTOP;
    assert_eq!(held.begin_after(later, Some(DAY_ENDS)), Some(None));
    assert!(!held.take(Ok(read_of(1, Vec::new()))));
    assert_eq!(held.due_after(later, Some(DAY_ENDS)), Some(BACKSTOP));
    // A new notice is read at once as ever.
    held.apply_watch(WatchEvent::Notice(Notice {
        status_revision: 2,
        events_cursor: "c0".into(),
    }));
    assert_eq!(held.due_after(later, Some(DAY_ENDS)), Some(Duration::ZERO));
    assert_eq!(held.begin_after(later, Some(DAY_ENDS)), Some(None));
    // A fresh reply holds no ended period: back to the watch alone.
    assert!(held.take(Ok(read_of(2, Vec::new()))));
    assert_eq!(held.due_after(later, None), None);
    // The next boundary that passes gets its own read at once.
    assert_eq!(held.begin_after(later, Some(MONTH_ENDS)), Some(None));
    // A failure keeps its retry wait, not the boundary's.
    assert!(!held.take(Err(Unread::Refused("busy".into()))));
    let retry = super::super::retry_wait(1);
    assert_eq!(held.due_after(later, Some(MONTH_ENDS)), Some(retry));
    assert_eq!(held.begin_after(later, Some(MONTH_ENDS)), None);
    assert_eq!(
        held.begin_after(later + retry, Some(MONTH_ENDS)),
        Some(None)
    );
}

#[test]
fn a_status_that_leaves_out_or_mistypes_a_member_it_needs_is_refused_whole() {
    assert!(status_reply(&edited(OWNER, DAY_ONE, |_| {})).is_ok());
    for body in [
        json!({"result": "limits"}),
        json!({"result": null}),
        // Read member by member in order, this list would pass for the four
        // members the reply needs.
        json!({"result": [1, "refuse", {}, 0]}),
    ] {
        assert!(
            status_reply(&serde_json::to_vec(&body).unwrap()).is_err(),
            "{body}"
        );
    }
    for (member, wrong) in [
        ("status_revision", json!("1767268801000")),
        ("status_revision", json!(-1)),
        ("at_limit", json!(5)),
        ("alfonso_default", json!(null)),
        ("alfonso_default", json!([20_000_000_000u64])),
        ("alfonso_default", json!({"day_nanos": "20"})),
        ("unresolved_unmatched_metered_calls", json!(0.5)),
    ] {
        let absent = edited(OWNER, DAY_ONE, |result| put(result, member, None));
        assert!(status_reply(&absent).is_err(), "{member} left out");
        let mistyped = edited(OWNER, DAY_ONE, |result| put(result, member, Some(&wrong)));
        assert!(status_reply(&mistyped).is_err(), "{member}: {wrong}");
    }
    // A way of meeting a limit this build doesn't know is kept as sent.
    let unknown = edited(OWNER, DAY_ONE, |result| {
        put(result, "at_limit", Some(&json!("ask_twice")));
    });
    assert_eq!(
        status_reply(&unknown).unwrap().0.at_limit,
        AtLimit::Other("ask_twice".into())
    );
}

#[test]
fn an_overall_period_this_app_cannot_read_leaves_the_other_with_its_reached() {
    let crossed = "status-crossed.reply.json";
    let (whole, _) = status_reply(&sample(crossed)).unwrap();
    // The sample's day is reached and its month isn't. Each kept period is
    // made reached here, so its own word is seen to stay.
    let reached = |period: &Option<Period>| Period {
        reached: true,
        ..period.clone().unwrap()
    };
    for (member, bad) in [
        ("priced_nanos", None),
        ("held_nanos", Some(json!("0"))),
        ("estimated_nanos", Some(json!(-1))),
        ("estimated_nanos", Some(json!(1.5))),
        ("reached", None),
        ("reached", Some(json!("yes"))),
        ("limit_nanos", Some(json!("11"))),
    ] {
        for (broken, kept) in [("day", "month"), ("month", "day")] {
            let body = edited(OWNER, crossed, |result| {
                result["overall"][kept]["reached"] = json!(true);
                put(&mut result["overall"][broken], member, bad.as_ref());
            });
            let (status, unreadable) = status_reply(&body).unwrap();
            let case = format!("{broken} {member}: {bad:?}");
            let (gone, stays, expected) = if broken == "day" {
                (
                    &status.overall.day,
                    &status.overall.month,
                    reached(&whole.overall.month),
                )
            } else {
                (
                    &status.overall.month,
                    &status.overall.day,
                    reached(&whole.overall.day),
                )
            };
            // Unknown, never a period of zero.
            assert_eq!(*gone, None, "{case}");
            assert_eq!(stays.as_ref(), Some(&expected), "{case}");
            assert_eq!(unreadable.len(), 1, "{case}: {unreadable:?}");
            assert_eq!(status.alfonso, whole.alfonso, "{case}");
            assert!(status.skipped.is_empty(), "{case}");
        }
    }
    // An overall that isn't an object leaves both periods unknown, and the
    // rest of the reply stands.
    let body = edited(OWNER, crossed, |result| {
        put(result, "overall", Some(&json!([])));
    });
    let (status, _) = status_reply(&body).unwrap();
    assert_eq!((&status.overall.day, &status.overall.month), (&None, &None));
    assert_eq!(status.project, whole.project);
}

#[test]
fn a_named_row_with_a_part_this_app_cannot_read_is_left_out_alone() {
    let (whole, _) = status_reply(&sample(DAY_ONE)).unwrap();
    for (period, member, bad) in [
        ("month", "priced_nanos", None),
        ("day", "held_nanos", Some(json!(null))),
        ("day", "reached", Some(json!(1))),
        ("month", "limit_nanos", Some(json!(-5))),
        ("month", "source", Some(json!(3))),
    ] {
        let body = edited(OWNER, DAY_ONE, |result| {
            put(
                &mut result["alfonso"]["example-alfonso"][period],
                member,
                bad.as_ref(),
            );
        });
        let (status, unreadable) = status_reply(&body).unwrap();
        let case = format!("{period} {member}: {bad:?}");
        assert_eq!(status.alfonso, Some(BTreeMap::new()), "{case}");
        assert_eq!(
            status.skipped.alfonso,
            BTreeSet::from(["example-alfonso".to_owned()]),
            "{case}"
        );
        assert_eq!(unreadable.len(), 1, "{case}: {unreadable:?}");
        assert_eq!(status.overall, whole.overall, "{case}");
        assert_eq!(status.project, whole.project, "{case}");
        assert_eq!(status.sign_in, whole.sign_in, "{case}");
    }
}

#[test]
fn status_diagnostics_name_fields_without_copying_values_or_identifiers() {
    let marker = "example-private-value";
    let malformed = edited(FLEET, "status-in-period.reply.json", |result| {
        result["time_zone"] = json!([marker]);
        result["when_unreachable"] = json!([marker]);
        result["synced_at_ms"] = json!(marker);
        result["computers"][0]["name"] = json!([marker]);
        result["overall"]["day"]["estimated_nanos"] = json!(marker);
        result["overall"]["month"]["by_computer"][marker] = json!([marker]);
        result["sign_in"] = json!({marker: {"day": marker}});
        result["project"] = json!([marker]);
    });
    let (status, lines) = status_reply(&malformed).unwrap();
    assert!(status.skipped.sign_in.contains(marker));
    for field in [
        "time_zone",
        "when_unreachable",
        "synced_at_ms",
        "name",
        "estimated_nanos",
        "report",
        "sign-in",
        "project",
    ] {
        assert!(lines.iter().any(|line| line.contains(field)), "{field}");
    }
    assert!(lines.iter().all(|line| !line.contains(marker)));
    let refused = edited(OWNER, DAY_ONE, |result| {
        result["status_revision"] = json!(marker)
    });
    assert!(!status_reply(&refused).unwrap_err().contains(marker));
    let events = edited(OWNER, "events.reply.json", |result| {
        result["rows"][0]["at_ms"] = json!(marker);
    });
    let (_, _, lines) = events_reply(&events).unwrap();
    assert_eq!(lines, ["cannot read spending limit event 0"]);
}

#[test]
fn a_named_map_this_app_cannot_read_is_unknown_not_empty() {
    let (whole, _) = status_reply(&sample(DAY_ONE)).unwrap();
    for bad in [
        Some(json!([])),
        Some(json!(null)),
        Some(json!("rows")),
        None,
    ] {
        let body = edited(OWNER, DAY_ONE, |result| {
            put(result, "project", bad.as_ref())
        });
        let (status, unreadable) = status_reply(&body).unwrap();
        assert_eq!(status.project, None, "{bad:?}");
        // No row was skipped: what the map held is unknown as a whole.
        assert!(status.skipped.is_empty(), "{bad:?}");
        assert_eq!(unreadable.len(), 1, "{bad:?}: {unreadable:?}");
        assert_eq!(status.alfonso, whole.alfonso, "{bad:?}");
        assert_eq!(status.sign_in, whole.sign_in, "{bad:?}");
        assert_eq!(status.overall, whole.overall, "{bad:?}");
    }
    // A readable map that doesn't list a row says that row spent nothing:
    // a known zero, with no gap.
    let body = edited(OWNER, DAY_ONE, |result| {
        put(&mut result["project"], "example-project", None);
    });
    let (status, unreadable) = status_reply(&body).unwrap();
    assert_eq!(status.project, Some(BTreeMap::new()));
    assert!(status.skipped.is_empty());
    assert!(unreadable.is_empty(), "{unreadable:?}");
}

#[test]
fn a_reset_this_app_cannot_use_drops_only_that_reset() {
    let (whole, _) = status_reply(&sample(DAY_ONE)).unwrap();
    let row = |status: &Status| status.alfonso.as_ref().unwrap()["example-alfonso"].clone();
    for bad in [
        None,
        Some(json!(null)),
        Some(json!("1767312000000")),
        Some(json!(1.5)),
        Some(json!(0)),
        Some(json!(-1)),
        // Past the end of any calendar this app can show.
        Some(json!(i64::MAX)),
        Some(json!(u64::MAX)),
    ] {
        let body = edited(OWNER, DAY_ONE, |result| {
            put(&mut result["overall"]["day"], "resets_at_ms", bad.as_ref());
            put(
                &mut result["alfonso"]["example-alfonso"]["month"],
                "resets_at_ms",
                bad.as_ref(),
            );
        });
        let (status, unreadable) = status_reply(&body).unwrap();
        let day = Period {
            resets_at_ms: None,
            ..whole.overall.day.clone().unwrap()
        };
        assert_eq!(status.overall.day, Some(day), "{bad:?}");
        assert_eq!(status.overall.month, whole.overall.month, "{bad:?}");
        // The row is kept, with only its month's reset gone.
        let mut expected = row(&whole);
        expected.month.resets_at_ms = None;
        assert_eq!(row(&status), expected, "{bad:?}");
        assert!(status.skipped.is_empty(), "{bad:?}");
        assert_eq!(unreadable.len(), 2, "{bad:?}: {unreadable:?}");
    }
    // A reset already past is a period that has run out, not a bad one.
    let past = edited(OWNER, DAY_ONE, |result| {
        put(
            &mut result["overall"]["day"],
            "resets_at_ms",
            Some(&json!(1)),
        );
    });
    let (status, unreadable) = status_reply(&past).unwrap();
    assert_eq!(status.overall.day.unwrap().resets_at_ms, Some(1));
    assert!(unreadable.is_empty(), "{unreadable:?}");
}

#[test]
fn a_blank_or_missing_time_zone_is_left_out_and_every_amount_stands() {
    let (whole, _) = status_reply(&sample(DAY_ONE)).unwrap();
    for zone in [
        None,
        Some(json!("")),
        Some(json!("  ")),
        Some(json!(null)),
        Some(json!(3)),
    ] {
        let body = edited(OWNER, DAY_ONE, |result| {
            put(result, "time_zone", zone.as_ref());
        });
        let (status, _) = status_reply(&body).unwrap();
        assert_eq!(status.time_zone, None, "{zone:?}");
        assert_eq!(
            Status {
                time_zone: whole.time_zone.clone(),
                ..status
            },
            whole,
            "{zone:?}"
        );
    }
}

#[test]
fn the_fleet_members_read_as_sent() {
    let (status, unreadable) =
        status_reply(&recording(FLEET, "status-in-period.reply.json")).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let fleet = &status.fleet;
    assert_eq!(
        fleet.computers,
        Sent::Read(vec![
            Computer {
                id: Some(LOCAL.into()),
                this: Some(true),
                name: None,
                time_zone: None,
                // This computer's own entry hasn't written a report.
                written_at_ms: Stamp::Never,
                stale: Some(false),
                limits_match: Some(true),
                differs: None,
            },
            Computer {
                id: Some(REMOTE.into()),
                this: Some(false),
                name: None,
                time_zone: None,
                written_at_ms: Stamp::At(1_767_340_800_000),
                stale: Some(false),
                limits_match: Some(true),
                differs: None,
            },
        ])
    );
    let dollars = |priced: u64, held: u64, estimated: u64| Report {
        paid_extras: None,
        priced_nanos: priced * 1_000_000_000,
        held_nanos: held * 1_000_000_000,
        estimated_nanos: estimated * 1_000_000_000,
    };
    let both = ByComputer {
        reports: BTreeMap::from([
            (LOCAL.to_owned(), dollars(5, 2, 0)),
            (REMOTE.to_owned(), dollars(2, 1, 1)),
        ]),
        malformed: BTreeSet::new(),
    };
    assert_eq!(fleet.day, Sent::Read(both.clone()));
    assert_eq!(fleet.month, Sent::Read(both));
    assert_eq!(fleet.synced_at_ms, Stamp::Never);
    assert_eq!(
        fleet.when_unreachable,
        Sent::Read(WhenUnreachable::KeepGoing)
    );

    // A stale computer with no report today still reports this month.
    let (status, _) = status_reply(&recording(FLEET, "status-stale-rollover.reply.json")).unwrap();
    let Sent::Read(computers) = &status.fleet.computers else {
        panic!("{:?}", status.fleet.computers)
    };
    assert_eq!(
        (computers[1].stale, computers[1].limits_match),
        (Some(true), Some(false))
    );
    let (Sent::Read(day), Sent::Read(month)) = (&status.fleet.day, &status.fleet.month) else {
        panic!("{:?}", status.fleet)
    };
    assert!(!day.reports.contains_key(REMOTE));
    assert_eq!(month.reports[REMOTE].counted_nanos(), 4_000_000_000);
}

#[test]
fn a_reported_zero_is_not_the_same_as_no_report() {
    let rollover = "status-stale-rollover.reply.json";
    // The Spending Tracker's v1.1 changes, made to the published v1 sample
    // in this test alone: computers may carry a name, `in_period` is gone,
    // and each period's `by_computer` lists a computer that reported zero.
    let v1_1 = edited(FLEET, rollover, |result| {
        for computer in result["computers"].as_array_mut().unwrap() {
            put(computer, "in_period", None);
            // Names need not be unique; both are kept as sent.
            computer["name"] = json!("Studio");
        }
        result["overall"]["day"]["by_computer"][REMOTE] =
            json!({"priced_nanos": 0, "held_nanos": 0, "estimated_nanos": 0});
    });
    let read = |body: &[u8]| {
        let (status, unreadable) = status_reply(body).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        status
    };
    let v1 = read(&recording(FLEET, rollover));
    let v1_1 = read(&v1_1);
    let Sent::Read(none) = &v1.fleet.day else {
        panic!("{:?}", v1.fleet.day)
    };
    assert!(!none.reports.contains_key(REMOTE));
    assert!(!none.malformed.contains(REMOTE));
    let Sent::Read(zero) = &v1_1.fleet.day else {
        panic!("{:?}", v1_1.fleet.day)
    };
    assert_eq!(
        zero.reports.get(REMOTE),
        Some(&Report {
            paid_extras: None,
            priced_nanos: 0,
            held_nanos: 0,
            estimated_nanos: 0,
        })
    );
    assert_eq!(zero.reports[REMOTE].counted_nanos(), 0);
    // The totals are the service's in both, never summed from the reports.
    assert_eq!(v1.overall, v1_1.overall);
    let Sent::Read(computers) = &v1_1.fleet.computers else {
        panic!("{:?}", v1_1.fleet.computers)
    };
    assert!(
        computers
            .iter()
            .all(|computer| computer.name.as_deref() == Some("Studio"))
    );
    // A blank name is no name.
    let blank = edited(FLEET, rollover, |result| {
        result["computers"][1]["name"] = json!(" ");
    });
    let Sent::Read(computers) = read(&blank).fleet.computers else {
        panic!("the computers should read")
    };
    assert_eq!(computers[1].name, None);
}

#[test]
fn a_sync_time_sent_as_null_is_not_one_left_out() {
    let local = "status-local.reply.json";
    let synced = |value: Option<Value>| {
        let body = edited(FLEET, local, |result| {
            put(result, "synced_at_ms", value.as_ref());
        });
        status_reply(&body).unwrap().0.fleet.synced_at_ms
    };
    let (status, _) = status_reply(&recording(FLEET, local)).unwrap();
    assert_eq!(status.fleet.synced_at_ms, Stamp::Never);
    assert_eq!(synced(None), Stamp::Absent);
    assert_eq!(
        synced(Some(json!(1_767_340_800_000u64))),
        Stamp::At(1_767_340_800_000)
    );
    // A time in the future is kept as sent: what it proves is for the page
    // to say.
    assert_eq!(
        synced(Some(json!(4_000_000_000_000u64))),
        Stamp::At(4_000_000_000_000)
    );
    assert_eq!(synced(Some(json!("1767340800000"))), Stamp::Unreadable);
    assert_eq!(synced(Some(json!(1.5))), Stamp::Unreadable);
}

#[test]
fn what_differs_on_a_computer_reads_without_what_this_app_does_not_know() {
    let differs = |sent: Option<Value>| {
        let body = edited(FLEET, "status-in-period.reply.json", |result| {
            put(&mut result["computers"][1], "differs", sent.as_ref());
        });
        let (status, unreadable) = status_reply(&body).unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        let Sent::Read(computers) = status.fleet.computers else {
            panic!("the computers should read")
        };
        computers[1].differs.clone()
    };
    assert_eq!(differs(None), None, "too old to say");
    assert_eq!(differs(Some(json!([]))), Some(vec![]));
    assert_eq!(
        differs(Some(json!([
            {"what": "limits"},
            {"what": "at_limit", "here": "card", "there": "refuse"},
            {"what": "when_unreachable", "here": "keep_going", "there": "stop"},
            {"what": "time_zone", "here": "Europe/Madrid", "there": "Europe/London"},
        ]))),
        Some(vec![
            Difference::Limits,
            Difference::StopsAtLimit,
            Difference::StopsUnreachable,
            Difference::TimeZone("Europe/London".into()),
        ])
    );
    assert_eq!(
        differs(Some(json!([
            {"what": "at_limit", "here": "refuse", "there": "card"},
            {"what": "when_unreachable", "here": "stop", "there": "keep_going"},
        ]))),
        Some(vec![Difference::AsksAtLimit, Difference::GoesOnUnreachable])
    );
    assert_eq!(
        differs(Some(json!([
            {"what": "currency", "here": "USD", "there": "EUR"},
            {"what": "at_limit", "here": "card", "there": "warn"},
            {"what": "time_zone", "here": "Europe/Madrid"},
            "limits",
        ]))),
        Some(vec![])
    );
}

#[test]
fn a_fleet_member_this_app_cannot_read_leaves_the_rest_standing() {
    let in_period = "status-in-period.reply.json";
    let (whole, _) = status_reply(&recording(FLEET, in_period)).unwrap();
    let fleet = |change: &dyn Fn(&mut Value)| {
        let (status, unreadable) = status_reply(&edited(FLEET, in_period, change)).unwrap();
        // Nothing outside the fleet members moves.
        assert_eq!(
            Status {
                fleet: whole.fleet.clone(),
                ..status.clone()
            },
            whole
        );
        (status.fleet, unreadable.len())
    };
    let Sent::Read(computers) = &whole.fleet.computers else {
        panic!("{:?}", whole.fleet.computers)
    };
    for (member, bad) in [
        ("computer", json!(7)),
        ("this", json!("yes")),
        ("name", json!(5)),
        ("time_zone", json!(3)),
        ("written_at_ms", json!("x")),
        ("stale", json!(null)),
        ("limits_match", json!(1)),
        ("differs", json!("limits")),
    ] {
        let (read, lines) = fleet(&|result| result["computers"][1][member] = bad.clone());
        let mut expected = computers[1].clone();
        match member {
            "computer" => expected.id = None,
            "this" => expected.this = None,
            "name" => expected.name = None,
            "time_zone" => expected.time_zone = None,
            "written_at_ms" => expected.written_at_ms = Stamp::Unreadable,
            "stale" => expected.stale = None,
            "limits_match" => expected.limits_match = None,
            _ => {} // Left out before the change, and unknown after it.
        }
        let only = Fleet {
            computers: Sent::Read(vec![computers[0].clone(), expected]),
            ..whole.fleet.clone()
        };
        assert_eq!((read, lines), (only, 1), "{member}");
    }
    // An entry that isn't an object keeps its place, with nothing known.
    let (read, _) = fleet(&|result| result["computers"][1] = json!("junk"));
    let unknown = Computer {
        id: None,
        this: None,
        name: None,
        time_zone: None,
        written_at_ms: Stamp::Unreadable,
        stale: None,
        limits_match: None,
        differs: None,
    };
    assert_eq!(
        read.computers,
        Sent::Read(vec![computers[0].clone(), unknown])
    );
    let (read, lines) = fleet(&|result| result["computers"] = json!({}));
    let only = Fleet {
        computers: Sent::Unreadable,
        ..whole.fleet.clone()
    };
    assert_eq!((read, lines), (only, 1));
    // An unreadable map is a gap, never an empty one; the other period's
    // map still reads.
    for bad in [json!([]), json!(null), json!("cells")] {
        let (read, lines) = fleet(&|result| result["overall"]["day"]["by_computer"] = bad.clone());
        let only = Fleet {
            day: Sent::Unreadable,
            ..whole.fleet.clone()
        };
        assert_eq!((read, lines), (only, 1), "{bad}");
    }
    // A report this app can't read is unknown, and the other reports stand.
    let Sent::Read(month) = &whole.fleet.month else {
        panic!("{:?}", whole.fleet.month)
    };
    for bad in [None, Some(json!("2000000000"))] {
        let (read, lines) = fleet(&|result| {
            put(
                &mut result["overall"]["month"]["by_computer"][REMOTE],
                "priced_nanos",
                bad.as_ref(),
            );
        });
        let only = Fleet {
            month: Sent::Read(ByComputer {
                reports: BTreeMap::from([(LOCAL.to_owned(), month.reports[LOCAL].clone())]),
                malformed: BTreeSet::from([REMOTE.to_owned()]),
            }),
            ..whole.fleet.clone()
        };
        assert_eq!((read, lines), (only, 1), "{bad:?}");
    }
    // A rule word this build doesn't know is kept as sent.
    for (sent, expected, lines) in [
        (json!("stop"), Sent::Read(WhenUnreachable::Stop), 0),
        (
            json!("pause_all"),
            Sent::Read(WhenUnreachable::Other("pause_all".into())),
            0,
        ),
        (json!(3), Sent::Unreadable, 1),
    ] {
        let (read, read_lines) = fleet(&|result| result["when_unreachable"] = sent.clone());
        assert_eq!(read.when_unreachable, expected, "{sent}");
        assert_eq!(read_lines, lines, "{sent}");
    }
    // `in_period` and `mirror_lag_ms` are not read at all.
    let (read, lines) = fleet(&|result| {
        result["mirror_lag_ms"] = json!("x");
        for computer in result["computers"].as_array_mut().unwrap() {
            computer["in_period"] = json!("maybe");
        }
    });
    assert_eq!((read, lines), (whole.fleet.clone(), 0));
    // With the period itself unreadable, whether it carried a map is
    // unknown too.
    let body = edited(FLEET, in_period, |result| {
        result["overall"]["day"] = json!(7);
    });
    let (status, _) = status_reply(&body).unwrap();
    assert_eq!(status.overall.day, None);
    assert_eq!(status.fleet.day, Sent::Unreadable);
    assert_eq!(status.fleet.month, whole.fleet.month);
}
