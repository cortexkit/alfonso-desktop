//! What the frames of an overview's watch add up to, and when the watch is
//! opened again. The frames are basal's recordings
//! (`fixtures/flows-overview-watch-v2/`), or ones built from their
//! rows where a test says so.

use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, VecDeque},
};

use serde_json::json;
use tokio::sync::mpsc::unbounded_channel;

use super::super::{Flows, removed_page, removed_params};
use super::*;
use crate::wire::{conn::fake, renew_snapshot};

const ALL: Scope = None;

fn recorded(name: &str) -> Value {
    serde_json::from_str(match name {
        "snapshot" => fixture!("flows-overview-watch-v2/snapshot.json"),
        "changes" => fixture!("flows-overview-watch-v2/changes.json"),
        "fallback" => fixture!("flows-overview-watch-v2/fallback-snapshot.json"),
        "only-removed" => fixture!("flows-overview-watch-v2/overview-only-removed.json"),
        other => panic!("no recording {other}"),
    })
    .unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// `body` as a whole read gives it.
fn whole(body: &Value) -> Overview {
    let (overview, unreadable) = overview(body).unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    overview
}

fn hint(digest: &str) -> Value {
    json!({"frame": "hint", "digest": digest})
}

/// The recorded change with `edit` made to it.
fn changes(edit: impl FnOnce(&mut Value)) -> Value {
    let mut frame = recorded("changes");
    edit(&mut frame);
    frame
}

/// The app's flows behind one open watch.
#[derive(Default)]
struct Watched {
    sent: Sent,
    held: Flows,
}

impl Watched {
    /// Takes `frame` as the app does; gives the rows it couldn't read.
    fn frame(&mut self, frame: &Value) -> Result<Vec<String>, String> {
        let event = self.sent.take(&bytes(frame))?;
        let unreadable = match &event {
            SnapshotEvent::Versioned(_, _, unreadable, _) => unreadable.clone(),
            _ => Vec::new(),
        };
        self.held.apply_event(ALL, event);
        Ok(unreadable)
    }

    fn shown(&self) -> &Overview {
        self.held.lists[&ALL].as_ref().unwrap()
    }

    fn ids(&self) -> Vec<&str> {
        self.shown().flows.iter().map(|f| f.id.as_str()).collect()
    }
}

/// Basal's list before the recorded change.
fn opened() -> Watched {
    let mut watched = Watched::default();
    watched.frame(&recorded("snapshot")).unwrap();
    watched
}

/// The recorded snapshot's body after the recorded change, put together from
/// the raw rows with nothing of the code under test.
fn body_after_changes() -> Value {
    let (mut body, frame) = (recorded("snapshot")["body"].take(), recorded("changes"));
    let mut rows = BTreeMap::new();
    for row in body["flows"].as_array().unwrap() {
        rows.insert(row["flow_id"].as_str().unwrap().to_owned(), row.clone());
    }
    rows.remove("flow-b").unwrap();
    for row in frame["flows"].as_array().unwrap() {
        rows.insert(row["flow_id"].as_str().unwrap().to_owned(), row.clone());
    }
    body["flows"] = rows.into_values().collect();
    for key in ["as_of_ms", "removed_count", "removed_next_cursor"] {
        body[key] = frame[key].clone();
    }
    body
}

#[test]
fn the_recorded_frames_in_their_order_give_the_list_a_whole_read_gives() {
    let mut watched = opened();
    assert_eq!(*watched.shown(), whole(&recorded("snapshot")["body"]));
    assert_eq!(watched.frame(&recorded("changes")), Ok(vec![]));
    assert_eq!(*watched.shown(), whole(&body_after_changes()));
    assert_eq!(
        watched.ids(),
        [
            "flow-a",
            "flow-c",
            "flow-new",
            "flow-watch-synthetic",
            "flow-x",
            "flow-y",
            "flow-z"
        ],
        "the new flow stands where a whole read lists it"
    );
    watched.frame(&recorded("fallback")).unwrap();
    assert_eq!(*watched.shown(), whole(&recorded("fallback")["body"]));
}

#[test]
fn a_change_to_another_state_is_not_applied_and_nothing_after_it_is() {
    let mut watched = opened();
    let before = watched.shown().clone();
    let other = changes(|frame| frame["base"] = "another state".into());
    assert!(watched.frame(&other).is_err());
    assert!(
        watched.frame(&recorded("changes")).is_err(),
        "what this watch says can't be relied on any longer"
    );
    assert_eq!(*watched.shown(), before, "the rows on screen stay");
    assert!(Watched::default().frame(&recorded("changes")).is_err());
}

#[test]
fn a_change_after_a_hint_waits_for_a_snapshot() {
    let mut watched = opened();
    let before = watched.shown().clone();
    let base = recorded("changes")["base"].clone();
    for digest in [base.as_str().unwrap(), "large"] {
        let mut watched = opened();
        watched.frame(&hint(digest)).unwrap();
        assert!(watched.frame(&recorded("changes")).is_err(), "{digest}");
        assert_eq!(*watched.shown(), before, "{digest}");
    }
    watched.frame(&hint("large")).unwrap();
    watched.frame(&recorded("snapshot")).unwrap();
    watched.frame(&recorded("changes")).unwrap();
    assert_eq!(*watched.shown(), whole(&body_after_changes()));
}

/// The answer to a read begun before a change came is older than the change,
/// whether the timer or a hint asked for it. What a read brings in turn
/// stays until the watch sends something newer, which goes by the watch's
/// own state and not by the read's.
#[test]
fn a_read_and_a_change_never_undo_the_newer_of_the_two() {
    let late = || overview(&recorded("snapshot")["body"]).map_err(Into::into);
    let after = whole(&body_after_changes());

    let mut watched = opened();
    let down = || SnapshotEvent::WatchDown(OP, None);
    watched.held.apply_event(ALL, down());
    assert!(watched.held.begin_list(&ALL));
    watched.frame(&recorded("changes")).unwrap();
    watched.held.apply_event(ALL, SnapshotEvent::Read(late()));
    assert_eq!(*watched.shown(), after, "the timed read was overtaken");

    let mut watched = Watched::default();
    watched.frame(&hint("large")).unwrap();
    watched.frame(&recorded("snapshot")).unwrap();
    watched.frame(&recorded("changes")).unwrap();
    let hinted = SnapshotEvent::HintRead(OP, "large".into(), late());
    watched.held.apply_event(ALL, hinted);
    assert_eq!(*watched.shown(), after, "the hint's read was overtaken");

    let mut watched = opened();
    watched.held.apply_event(ALL, down());
    assert!(watched.held.begin_list(&ALL));
    let mut body = recorded("fallback")["body"].take();
    body["as_of_ms"] = 1_777_593_602_000_i64.into();
    let read = SnapshotEvent::Read(overview(&body).map_err(Into::into));
    watched.held.apply_event(ALL, read);
    assert_eq!(*watched.shown(), whole(&body), "nothing newer came");
    watched.frame(&recorded("changes")).unwrap();
    assert_eq!(*watched.shown(), after);
}

#[test]
fn a_row_of_a_change_that_cannot_be_read_costs_only_itself() {
    let mut watched = opened();
    let frame = changes(|frame| {
        // The flow with a finished run, whose earlier row is held.
        frame["flows"][1].as_object_mut().unwrap().remove("state");
    });
    let unreadable = watched.frame(&frame).unwrap();
    assert_eq!(unreadable, ["flow flow-watch-synthetic has no state"]);
    assert_eq!(
        watched.ids(),
        ["flow-a", "flow-c", "flow-new", "flow-x", "flow-y", "flow-z"]
    );
    // Nor does it break what comes next.
    let next = json!({
        "frame": "changes", "base": frame["digest"], "digest": "next", "gone": [],
        "as_of_ms": 5, "removed_count": 1, "removed_next_cursor": null,
        "flows": [recorded("changes")["flows"][1]],
    });
    assert_eq!(watched.frame(&next), Ok(vec![]));
    assert_eq!(watched.ids()[3], "flow-watch-synthetic");
}

#[test]
fn a_change_that_cannot_be_read_at_all_is_a_missing_frame() {
    for (what, frame) in [
        ("no base", changes(|f| f["base"] = Value::Null)),
        ("no digest", changes(|f| f["digest"] = Value::Null)),
        ("no removals", changes(|f| f["gone"] = Value::Null)),
        ("a removal by number", changes(|f| f["gone"] = json!([5]))),
        ("no rows", changes(|f| f["flows"] = Value::Null)),
        ("a wrapped frame", json!({"result": recorded("changes")})),
        ("an unknown frame", json!({"frame": "later"})),
    ] {
        let mut watched = opened();
        let before = watched.shown().clone();
        assert!(watched.frame(&frame).is_err(), "{what}");
        assert_eq!(*watched.shown(), before, "{what}");
        assert!(watched.frame(&recorded("changes")).is_err(), "{what}");
    }
}

/// Reading a row this app can't read says so, which shows here that a
/// change reads no row but its own.
#[test]
fn a_change_makes_only_its_own_rows_again() {
    let mut snapshot = recorded("snapshot");
    let row = snapshot["body"]["flows"][0].as_object_mut().unwrap();
    row.remove("title");
    let mut watched = Watched::default();
    assert_eq!(watched.frame(&snapshot).unwrap().len(), 1);
    let before = watched.shown().clone();
    assert_eq!(watched.frame(&recorded("changes")), Ok(vec![]));
    for id in ["flow-c", "flow-x", "flow-y", "flow-z"] {
        let of = |overview: &Overview| overview.flows.iter().find(|f| f.id == id).cloned();
        assert_eq!(of(watched.shown()), of(&before), "{id}");
    }
}

/// A change doesn't carry whether the agents' workspaces could be read:
/// basal sends the whole overview when that changes.
#[test]
fn a_change_leaves_the_unread_workspaces_as_they_were() {
    let mut snapshot = recorded("snapshot");
    snapshot["body"]["workspace_membership"] = "unavailable".into();
    let mut watched = Watched::default();
    watched.frame(&snapshot).unwrap();
    watched.frame(&recorded("changes")).unwrap();
    assert!(watched.shown().membership_unknown);
}

/// What a watch in a test sends, and the refusal it ends with. One that ends
/// at a missing frame never gets as far as its refusal.
struct Stream(Vec<Value>, &'static str);

/// How a watch went: what each opening asked and after how many seconds, and
/// what the app was given.
struct Played {
    asked: Vec<(u64, Value)>,
    events: Vec<OverviewEvent>,
    refused: Refused,
}

impl Played {
    fn overviews(&self) -> usize {
        let overview = |e: &&OverviewEvent| matches!(e, SnapshotEvent::Versioned(..));
        self.events.iter().filter(overview).count()
    }

    /// Why the watch was down, each time the app was told.
    fn downs(&self) -> Vec<Option<&str>> {
        self.events
            .iter()
            .filter_map(|event| match event {
                SnapshotEvent::WatchDown(_, why) => Some(why.as_deref()),
                _ => None,
            })
            .collect()
    }
}

/// Runs the watch over `streams`, one for each opening with the number of
/// the connection it is opened over. The opening after the last never
/// answers.
async fn play(streams: Vec<(u64, Stream)>) -> Played {
    let started = Instant::now();
    let links: Vec<u64> = streams.iter().map(|(link, _)| *link).collect();
    let streams: RefCell<VecDeque<Stream>> =
        RefCell::new(streams.into_iter().map(|(_, stream)| stream).collect());
    let asked = RefCell::new(Vec::new());
    let opened = Cell::new(0);
    let refused = Refused::default();
    let wanted = AtomicI64::new(0);
    renew_snapshot(&wanted);
    let (tx, mut rx) = unbounded_channel();
    let open = |params: Value| {
        asked
            .borrow_mut()
            .push((started.elapsed().as_secs(), params.clone()));
        opened.set(opened.get() + 1);
        let stream = streams.borrow_mut().pop_front();
        async move {
            let Some(Stream(frames, code)) = stream else {
                return std::future::pending().await;
            };
            let frames = frames.iter().map(|frame| Ok(bytes(frame)));
            let (conn, _) = fake::refused_after(frames.collect::<Vec<_>>(), code);
            // The stand-in link stands for a paired computer, which this
            // watch is never opened on, so another watch's name goes with it.
            conn.watch(Op::CoreWorkGraphWatch, &params, Default::default())
                .await
        }
    };
    let link = || links.get(opened.get()).copied().unwrap_or(u64::MAX);
    let run = follow(open, link, &refused, &ALL, &wanted, &tx);
    // Time stands still but for the pauses, so this ends once the last
    // opening waits.
    assert!(timeout(Duration::from_secs(3600), run).await.is_err());
    let events = std::iter::from_fn(|| rx.try_recv().ok()).collect();
    Played {
        asked: asked.take(),
        events,
        refused,
    }
}

fn with() -> Value {
    json!({"changes": true})
}

fn without() -> Value {
    json!({})
}

#[tokio::test(start_paused = true)]
async fn an_older_service_is_asked_without_changes_until_the_next_connection() {
    let list = || vec![recorded("snapshot")];
    let played = play(vec![
        (7, Stream(vec![], "invalid_params")),
        (7, Stream(list(), "module_restarting")),
        (7, Stream(list(), "module_restarting")),
        (8, Stream(list(), "module_restarting")),
    ])
    .await;
    assert_eq!(
        played.asked,
        [
            (0, with()),
            (0, without()),
            (30, without()),
            (60, with()),
            (90, with())
        ]
    );
    assert_eq!(played.overviews(), 3);
    assert_eq!(
        played.downs().len(),
        3,
        "the app is told nothing of the param's refusal"
    );
    assert!(played.refused.changes.holds(7) && !played.refused.changes.holds(8));
}

#[tokio::test(start_paused = true)]
async fn no_other_refusal_is_taken_for_an_older_service() {
    for code in ["watch_limit_reached", "not_permitted", "internal"] {
        let played = play(vec![(7, Stream(vec![], code))]).await;
        assert_eq!(played.asked, [(0, with()), (30, with())], "{code}");
        assert!(!played.refused.changes.holds(7), "{code}");
    }
    // Refused without the param too, so something else is wrong with it.
    let played = play(vec![
        (7, Stream(vec![], "invalid_params")),
        (7, Stream(vec![], "invalid_params")),
    ])
    .await;
    assert_eq!(played.asked, [(0, with()), (0, without()), (30, with())]);
    assert_eq!(played.downs().len(), 1);
    assert!(!played.refused.changes.holds(7));
    // The service may have been updated by the time a new connection is made.
    let refusal = || Stream(vec![], "invalid_params");
    let played = play(vec![(7, refusal()), (8, refusal())]).await;
    assert_eq!(played.asked, [(0, with()), (0, with()), (0, with())]);
    // Nor is one that comes once the watch has sent something.
    let after = Stream(vec![recorded("snapshot")], "invalid_params");
    let played = play(vec![(7, after)]).await;
    assert_eq!(played.asked, [(0, with()), (30, with())]);
    assert!(!played.refused.changes.holds(7));
}

/// The first time a frame is missing the watch opens again nearly at once,
/// and the app is told nothing, so it reads nothing by itself meanwhile.
/// When that watch loses its next frame too, it waits as a watch that
/// failed does, longer each time.
#[tokio::test(start_paused = true)]
async fn a_missing_frame_opens_the_watch_again_and_a_second_right_after_waits() {
    let lost = || changes(|frame| frame["base"] = "a lost state".into());
    let gap = |frame: Value| Stream(vec![recorded("snapshot"), frame], "");
    let played = play(vec![
        (7, gap(lost())),
        (7, gap(json!({"frame": "later"}))),
        (7, gap(lost())),
        (
            7,
            Stream(vec![recorded("snapshot"), recorded("changes"), lost()], ""),
        ),
    ])
    .await;
    let times: Vec<u64> = played.asked.iter().map(|(at, _)| *at).collect();
    // The last of them took a change in between, so its gap is a first one.
    assert_eq!(times, [0, 1, 31, 91, 92]);
    assert!(played.asked.iter().all(|(_, params)| *params == with()));
    assert_eq!(played.overviews(), 5);
    let downs = played.downs();
    assert_eq!(downs.len(), 2);
    assert!(downs.iter().all(Option::is_some));
}

/// Basal's recorded page as a live reply gives it.
fn page() -> Result<Vec<u8>, CallError> {
    Ok(bytes(&json!({"result": recorded("only-removed")})))
}

fn refusal(code: &str) -> Result<Vec<u8>, CallError> {
    Err(fake::refused(code, "", None).into())
}

/// Reads one page over connection `link` with `answers` in turn; gives what
/// was asked and whether a page came.
async fn removed(
    refused: &Refused,
    link: u64,
    answers: Vec<Result<Vec<u8>, CallError>>,
) -> (Vec<Value>, bool) {
    let asked = RefCell::new(Vec::new());
    let answers = RefCell::new(VecDeque::from(answers));
    let result = removed_page(refused, link, &ALL, Some("next"), |params| {
        asked.borrow_mut().push(params);
        std::future::ready(answers.borrow_mut().pop_front().expect("an answer"))
    })
    .await;
    if let Ok(answer) = &result {
        let (page, unreadable) = super::super::overview_reply(answer).unwrap();
        assert!(unreadable.is_empty());
        assert_eq!(page.flows[0].state, "removed");
        assert_eq!(page.removed_count, Some(2));
        assert!(page.removed_next_cursor.is_some());
    }
    assert!(answers.borrow().is_empty());
    (asked.take(), result.is_ok())
}

#[tokio::test]
async fn removed_pages_ask_for_removed_flows_alone_unless_the_service_is_older() {
    let only = || removed_params(&ALL, Some("next"), true);
    let all = || removed_params(&ALL, Some("next"), false);
    let refused = Refused::default();
    let newer = removed(&refused, 7, vec![page()]).await;
    assert_eq!(newer, (vec![only()], true));

    let bad = vec![refusal("invalid_params"), refusal("invalid_params")];
    let bad = removed(&refused, 7, bad).await;
    assert_eq!(bad, (vec![only(), all()], false));
    let failed = removed(&refused, 7, vec![refusal("internal")]).await;
    assert_eq!(failed, (vec![only()], false), "neither says it is older");

    let older = removed(&refused, 7, vec![refusal("invalid_params"), page()]).await;
    assert_eq!(older, (vec![only(), all()], true));
    let again = removed(&refused, 7, vec![page()]).await;
    assert_eq!(again, (vec![all()], true), "remembered");
    let updated = removed(&refused, 8, vec![page()]).await;
    assert_eq!(updated, (vec![only()], true), "asked over a new connection");
}

/// A service with a plain list: what each frame is made from, and what the
/// watch's list must equal after it.
struct Service {
    rows: BTreeMap<String, Value>,
    removed: u64,
    state: u64,
    random: u64,
}

impl Service {
    fn below(&mut self, limit: u64) -> u64 {
        // Knuth's constants; the high bits are the random ones.
        self.random = self
            .random
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (self.random >> 33) % limit
    }

    fn body(&self) -> Value {
        json!({
            "as_of_ms": self.state, "removed_count": self.removed,
            "removed_next_cursor": null,
            "flows": self.rows.values().collect::<Vec<_>>(),
        })
    }

    fn snapshot(&self) -> Value {
        json!({"frame": "snapshot", "digest": self.state.to_string(), "body": self.body()})
    }

    /// Adds, changes or removes one to three flows, and gives the frame that
    /// says so.
    fn change(&mut self) -> Value {
        let base = self.state;
        self.state += 1;
        let (mut changed, mut gone) = (BTreeMap::new(), Vec::new());
        for _ in 0..=self.below(3) {
            // Few enough ids that each comes and goes again and again, and
            // of different lengths, so that they don't sort as numbers do.
            let id = format!("flow-{}", self.below(30));
            if changed.contains_key(&id) || gone.contains(&id) {
                continue;
            }
            if self.rows.contains_key(&id) && self.below(2) == 0 {
                self.rows.remove(&id);
                self.removed += 1;
                gone.push(id);
            } else {
                let mut row = recorded("snapshot")["body"]["flows"][0].take();
                row["flow_id"] = id.clone().into();
                row["title"] = format!("Title {}", self.state).into();
                self.rows.insert(id.clone(), row.clone());
                changed.insert(id, row);
            }
        }
        json!({
            "frame": "changes", "base": base.to_string(), "digest": self.state.to_string(),
            "as_of_ms": self.state, "removed_count": self.removed, "removed_next_cursor": null,
            "flows": changed.into_values().collect::<Vec<_>>(), "gone": gone,
        })
    }
}

#[test]
fn two_hundred_random_changes_keep_the_list_a_whole_read_gives() {
    let mut service = Service {
        rows: BTreeMap::new(),
        removed: 0,
        state: 1,
        random: 1224,
    };
    let mut watched = Watched::default();
    watched.frame(&service.snapshot()).unwrap();
    let (mut lost, mut gaps, mut wholes) = (false, 0, 0);
    let mut last = watched.shown().clone();
    for step in 0..200 {
        let change = service.change();
        match service.below(10) {
            0 => {
                lost = true;
                assert_eq!(*watched.shown(), last, "{step}");
                continue;
            }
            1 => {
                watched.frame(&service.snapshot()).unwrap();
                (lost, wholes) = (false, wholes + 1);
            }
            _ => {
                let taken = watched.frame(&change);
                assert_eq!(taken.is_err(), lost, "{step}: {taken:?}");
                if lost {
                    assert_eq!(*watched.shown(), last, "{step}: the rows stay");
                    // The watch opened again starts with the whole list.
                    watched.sent = Sent::default();
                    watched.frame(&service.snapshot()).unwrap();
                    (lost, gaps) = (false, gaps + 1);
                }
            }
        }
        last = whole(&service.body());
        assert_eq!(*watched.shown(), last, "{step}");
    }
    assert!(gaps > 5 && wholes > 5, "{gaps} gaps, {wholes} wholes");
}
