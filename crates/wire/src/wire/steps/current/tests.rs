use super::*;
use crate::wire::steps::{Event, ReadReply, Steps};
use serde_json::{Value, json};

fn exchanges() -> Vec<Value> {
    serde_json::from_str(fixture!("usage-steps-summary-v1/cases.json")).unwrap()
}

fn ask(ids: &[&str], count: usize) -> Request {
    let mut batches = Request::batches(ids.iter().map(|id| id.to_string()).collect(), count);
    assert_eq!(batches.len(), 1);
    batches.remove(0)
}

#[test]
fn a_moved_step_refreshes_its_old_chat_even_when_the_last_page_is_empty() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("usage-steps-summary-v1/changes.json")).unwrap();
    assert_eq!(rows.len(), 7);
    let bytes = |i: usize| serde_json::to_vec(&rows[i]["reply"]).unwrap();
    let first = ask(&["before", "after"], 50).read(&bytes(0)).unwrap();
    let mut walk = Interval::new(first.through, None);
    assert_eq!(walk.params(None), rows[1]["request"]["params"]);
    let moved = walk.read(&bytes(1)).unwrap().unwrap();
    assert!(moved.refresh.contains("before"));
    assert!(moved.details.contains("before") && moved.details.contains("after"));
    assert_eq!(moved.rows.len(), 1);
    assert_eq!(
        moved.rows[0].step.step_ref,
        first.sessions[0].bars[0].step_ref()
    );
    assert_eq!(moved.rows[0].session, "after");
    let subset = ask(&["before"], 50).read(&bytes(2)).unwrap();
    assert!(subset.sessions.is_empty());
    let mut catch_up = Interval::new(moved.through, Some(&subset));
    assert_eq!(catch_up.params(Some(1)), rows[3]["request"]["params"]);
    assert!(catch_up.read(&bytes(3)).unwrap().is_none());
    assert_eq!(catch_up.params(Some(1)), rows[4]["request"]["params"]);
    let finished = catch_up.read(&bytes(4)).unwrap().unwrap();
    assert!(finished.rows.is_empty(), "a zero prompt is not a chart bar");
    assert!(finished.refresh.contains("after"));
    assert_eq!(finished.newest_ms, subset.newest_ms);
    assert_eq!(finished.newest_valid_until_ms, subset.newest_valid_until_ms);
    assert_eq!(finished.through, subset.through);
    for i in [5, 6] {
        assert_eq!(catch_up.params(None), rows[i]["request"]["params"]);
        let next = catch_up.read(&bytes(i)).unwrap().unwrap();
        assert_eq!(next.rows.len(), usize::from(i == 5));
        assert_eq!(json!(next.through), "c5");
    }
}

#[test]
fn a_bounded_change_walk_cannot_skip_a_page_or_lose_the_global_expiry() {
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("usage-steps-summary-v1/changes.json")).unwrap();
    let first = ask(&["before", "after"], 50)
        .read(&serde_json::to_vec(&rows[0]["reply"]).unwrap())
        .unwrap();
    let mut walk = Interval::new(first.through, None);
    let mut start = rows[1]["reply"].clone();
    start["result"]["next"] = json!("c9");
    let mut read = |r: &Value| walk.read(&serde_json::to_vec(r).unwrap());
    assert!(read(&start).unwrap().is_none());
    assert!(read(&start).is_err(), "repeated continuation");
    let mut last = rows[4]["reply"].clone();
    assert!(read(&last).is_err(), "wrong through");
    last["result"]["through"] = json!("c2");
    let mut cut = last.clone();
    cut["result"].as_object_mut().unwrap().remove("next");
    assert!(read(&cut).is_err(), "a missing next is not null");
    let end = read(&last).unwrap().unwrap();
    assert_eq!(end.newest_ms, Some(3_999_999_999_997));
    assert_eq!(end.newest_valid_until_ms, Some(4_000_086_400_001));
    assert_eq!(end.refresh.len(), 2);
}

#[test]
fn live_and_historical_hosts_keep_their_own_names_and_origin() {
    let cases: Vec<Value> =
        serde_json::from_str(fixture!("usage-steps-hosts-v1/cases.json")).unwrap();
    let read = |i: usize| Hosts::read(&serde_json::to_vec(&cases[i]["reply"]).unwrap());
    let managed = read(0).unwrap();
    assert_eq!(managed.live, ["pi"]);
    assert_eq!(managed.history, ["opencode", "pi"]);
    let standalone = read(1).unwrap();
    assert_eq!(standalone.live, ["codex"]);
    assert_eq!(standalone.history, ["codex"]);
    let quiet = read(2).unwrap();
    assert!(quiet.live.is_empty() && quiet.history.is_empty());
    assert_eq!(quiet.through, managed.through);
    for i in 3..cases.len() {
        assert!(read(i).is_err());
    }
}

#[test]
fn the_recorded_snapshot_joins_at_the_first_unseen_step() {
    let cases = exchanges();
    assert_eq!(cases.len(), 4);
    let replay = |i: usize, request: Request| {
        assert_eq!(json!(request), cases[i]["request"]["params"]);
        request
            .read(&serde_json::to_vec(&cases[i]["reply"]).unwrap())
            .unwrap()
    };
    let first = replay(0, ask(&["quiet", "current"], 50));
    assert_eq!(json!(first.through), cases[1]["request"]["params"]["after"]);
    assert_eq!(first.sessions.len(), 1);
    let current = &first.sessions[0];
    assert_eq!(current.session, "current");
    assert_eq!(current.model.as_deref(), Some("model"));
    assert_eq!(current.provider.as_deref(), Some("anthropic"));
    assert_eq!(current.bars.len(), 2);
    assert_eq!(current.bars[0].cached(), None);
    assert_eq!(current.bars[1].cached(), Some(80));
    assert_eq!(current.bars[1].prompt, 90);
    assert_eq!(Some(current.last_at()), first.newest_ms);

    let page: ReadReply = decode(&serde_json::to_vec(&cases[1]["reply"]).unwrap()).unwrap();
    let next = replay(2, ask(&["current"], 1));
    assert_eq!(page.through, next.through);
    let full = Steps::default().apply(Event::Reply(page)).unwrap();
    let bar = &next.sessions[0].bars[0];
    let read = &full.sessions[0].bars[0];
    assert_eq!(bar.step_ref(), read.step_ref());
    assert_eq!(bar.harness(), read.harness());
    assert_eq!(bar.session(), read.session());
    assert_eq!(bar.cached(), read.cached());
    assert_eq!(bar.share(), read.share());
    assert_eq!(bar.at_ms, read.at_ms);
    assert_eq!(bar.order, 5);
    let empty = replay(3, ask(&[], 50));
    assert!(empty.sessions.is_empty());
    assert_eq!(empty.through, next.through);
    assert_eq!(empty.newest_ms, next.newest_ms);
}

#[test]
fn the_recorded_stopped_step_keeps_its_estimate_and_unknown_cache() {
    let case: Value =
        serde_json::from_str(fixture!("usage-steps-summary-v1/estimated-input.json")).unwrap();
    let request = ask(&["example"], 50);
    assert_eq!(json!(request), case["request"]["params"]);
    let snapshot = request
        .read(&serde_json::to_vec(&case["reply"]).unwrap())
        .unwrap();
    assert_eq!(json!(snapshot.through), "c1");
    let bar = &snapshot.sessions[0].bars[0];
    assert_eq!(bar.prompt, 64);
    assert!(bar.prompt_estimated());
    assert_eq!(bar.cached(), None);
    assert!(!bar.cached_estimated());
}

#[test]
fn a_missing_or_repeated_chat_cannot_advance_the_cursor() {
    let reply = &exchanges()[0]["reply"];
    let request = ask(&["current", "quiet"], 50);
    let read = |r: &Value| request.read(&serde_json::to_vec(r).unwrap());
    assert!(read(&reply["result"]).is_err());
    let a = &reply["result"]["sessions"][0];
    for sessions in [
        json!([a]),
        json!([a, a]),
        json!([a, {"session":"elsewhere","steps":[]}]),
    ] {
        let mut bad = reply.clone();
        bad["result"]["sessions"] = sessions;
        assert!(read(&bad).is_err());
    }
    let mut bad = reply.clone();
    bad["result"]["sessions"][0]["steps"]
        .as_array_mut()
        .unwrap()
        .reverse();
    assert!(read(&bad).is_err());
    let mut estimated = reply.clone();
    estimated["result"]["sessions"][0]["steps"][1]["estimated"] = json!(["input"]);
    let snapshot = read(&estimated).unwrap();
    let bar = &snapshot.sessions[0].bars[1];
    assert!(bar.prompt_estimated());
    assert!(!bar.cached_estimated());
    assert_eq!(bar.input(), None);
}

#[test]
fn a_wide_chart_splits_the_selection_without_repeating_a_chat() {
    let sessions: BTreeSet<_> = (0..401).map(|i| format!("chat{i}")).collect();
    for (width, sizes) in [(50, vec![200, 200, 1]), (100, vec![100, 100, 100, 100, 1])] {
        let batches = Request::batches(sessions.clone(), width);
        assert_eq!(
            batches.iter().map(|r| r.sessions.len()).collect::<Vec<_>>(),
            sizes
        );
        assert!(batches.iter().flat_map(|r| &r.sessions).eq(sessions.iter()));
    }
}
