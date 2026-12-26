use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::mpsc;

use super::{HeldPlans, PlansChange};
use crate::wire::conn::{Conn, PairedError, PairedFailure, PairedFuture, PairedLink, PairedStream};
use crate::wire::plan_change::{ApplyMode, Waiting};
use crate::wire::residence::{Reopen, Update, follow, notice_for_tests};
use crate::wire::start_status::StartNews;

const AGENT: &str = "agent_paired_0001";

fn notice(value: &Value) -> Update {
    Update::Notice(notice_for_tests(value.to_string().as_bytes()))
}

fn row(agent: &str, plan: Option<Value>) -> Value {
    let mut row = json!({"agentId": agent, "activity": "idle", "residence": null});
    if let Some(plan) = plan {
        row["plan"] = plan;
    }
    row
}

fn next_view(generation: u64) -> Value {
    json!({
        "pending": 2, "pending_generation": generation, "apply_mode": "next_view",
        "applies": "rebuild", "since_ms": 1_700_000_000_000_i64,
    })
}

fn batch(kind: &str, cursor: &str, last: bool, agents: Vec<Value>) -> Value {
    json!({"kind": kind, "cursor": cursor, "final": last, "agents": agents})
}

fn waiting(generation: u64) -> Waiting {
    serde_json::from_value(next_view(generation)).unwrap()
}

/// A plan counts from a whole resync until the watch ends: a patch or part
/// of a resync before the resync is whole, after a failure, says nothing.
#[test]
fn plans_count_only_from_a_whole_resync_until_the_watch_ends() {
    let mut held = HeldPlans::default();
    assert_eq!(held.apply(Update::Reopened), None);
    // A patch before any resync, and the first part of a split resync.
    assert_eq!(
        held.apply(notice(&batch(
            "changes",
            "c:1",
            true,
            vec![row(AGENT, Some(next_view(319)))]
        ))),
        None
    );
    assert_eq!(
        held.apply(notice(&batch(
            "resync",
            "c:2",
            false,
            vec![row(AGENT, Some(next_view(319)))]
        ))),
        None
    );
    assert_eq!(
        held.apply(notice(&batch(
            "changes",
            "c:2",
            true,
            vec![row("agent_paired_0002", None)]
        ))),
        Some(PlansChange::Whole(
            [(AGENT.to_owned(), waiting(319))].into()
        ))
    );
    // A patch that leaves the plan as it was reports nothing; one that
    // changes the generation reports the new plan.
    assert_eq!(
        held.apply(notice(&batch(
            "changes",
            "c:3",
            true,
            vec![json!({"agentId": AGENT, "activity": "busy"})]
        ))),
        None
    );
    assert_eq!(
        held.apply(notice(&batch(
            "changes",
            "c:4",
            true,
            vec![json!({"agentId": AGENT, "plan": next_view(320)})]
        ))),
        Some(PlansChange::Rows(vec![(
            AGENT.to_owned(),
            Some(waiting(320))
        )]))
    );
    assert_eq!(held.apply(Update::Ended), Some(PlansChange::Lost));
    assert_eq!(held.apply(Update::Reopened), None);
    // What comes before the next whole resync counts for nothing, even a
    // final part.
    assert_eq!(
        held.apply(notice(&batch(
            "changes",
            "c:5",
            true,
            vec![json!({"agentId": AGENT, "plan": next_view(321)})]
        ))),
        None
    );
    assert_eq!(
        held.apply(notice(&batch(
            "resync",
            "c:6",
            true,
            vec![row(AGENT, Some(next_view(320)))]
        ))),
        Some(PlansChange::Whole(
            [(AGENT.to_owned(), waiting(320))].into()
        ))
    );
}

/// What a paired computer says of its Fonsos' starts leaves here beside the
/// plans: of every row with a whole resync, then of the rows a notice names a
/// status for, and of none while the report isn't whole.
#[test]
fn starts_are_said_only_by_a_whole_report() {
    let status = json!({"state": "failed", "code": "note_failed", "text": "It isn't there.",
        "retrying": true});
    let said = |held: &mut HeldPlans, value: Value| {
        held.apply(notice(&value));
        held.take_starts()
    };
    let mut held = HeldPlans::default();
    let mut waits = row(AGENT, None);
    waits["status"] = status;
    let patch = |row: Value| batch("changes", "c:1", true, vec![row]);
    assert_eq!(said(&mut held, patch(waits.clone())), []);
    assert_eq!(
        said(&mut held, batch("resync", "c:2", false, vec![waits])),
        []
    );
    let whole = said(&mut held, patch(row("agent_paired_0002", None)));
    assert_eq!(whole.len(), 2);
    for (agent, news) in whole {
        assert_eq!(
            matches!(news, Some(StartNews::Not(_))),
            agent == AGENT,
            "{agent}: {news:?}"
        );
    }
    assert_eq!(
        said(
            &mut held,
            patch(json!({"agentId": AGENT, "activity": "busy"}))
        ),
        []
    );
    assert_eq!(
        said(&mut held, patch(json!({"agentId": AGENT, "status": 9}))),
        [(AGENT.to_owned(), None)]
    );
    assert_eq!(
        said(&mut held, patch(json!({"agentId": AGENT, "status": null}))),
        [(AGENT.to_owned(), Some(StartNews::Absent))]
    );
    held.apply(Update::Ended);
    assert_eq!(held.take_starts(), []);
}

/// A plan applied, an Alfonso that left the fleet, and the pinned watch's
/// rows, each as the fleet watch reports them.
#[test]
fn applied_and_removed_rows_take_their_plans_away() {
    let pinned: Value = serde_json::from_str(fixture!(
        "plan-change-view-v1/fleet-status-watch-inherited-explicit.json"
    ))
    .unwrap();
    let mut held = HeldPlans::default();
    let Some(PlansChange::Whole(plans)) = held.apply(notice(&pinned["replies"][0])) else {
        panic!("the pinned resync is whole");
    };
    let plan = &plans["switch-app-head"];
    assert_eq!(
        (plan.pending_generation, plan.apply_mode),
        (Some(189), Some(ApplyMode::Now))
    );
    // Scheduled plans are reported as they are; the rules that read them
    // decide they are not offered.
    assert!(plan.scheduled());
    assert_eq!(
        held.apply(notice(&pinned["replies"][1])),
        Some(PlansChange::Rows(vec![("switch-app-head".into(), None)]))
    );
    held.apply(notice(&batch(
        "changes",
        "c:9",
        true,
        vec![row(AGENT, Some(next_view(319)))],
    )));
    assert_eq!(
        held.apply(notice(&batch(
            "changes",
            "c:10",
            true,
            vec![json!({"agentId": AGENT, "removed": true})]
        ))),
        Some(PlansChange::Rows(vec![(AGENT.to_owned(), None)]))
    );
}

/// One watch the fake computer opens: what it sends, then how it ends.
struct Script {
    events: VecDeque<Vec<u8>>,
    end: End,
}

enum End {
    Clean,
    Refused,
    /// Stays open, sending nothing more.
    Open,
}

/// A paired computer whose fleet watches follow `scripts`, one per watch,
/// recording each watch's parameters.
#[derive(Default)]
struct Computer {
    scripts: Mutex<VecDeque<Script>>,
    opened: Mutex<Vec<(&'static str, &'static str, Value)>>,
}

struct Stream(Script);

impl PairedStream for Stream {
    fn next(&mut self) -> PairedFuture<'_, Result<Option<Vec<u8>>, PairedError>> {
        let next = match self.0.events.pop_front() {
            Some(event) => Some(Ok(Some(event))),
            None => match self.0.end {
                End::Clean => Some(Ok(None)),
                End::Refused => Some(Err(PairedError::Refused {
                    code: "forbidden".into(),
                    message: "not shared".into(),
                    detail: None,
                })),
                End::Open => None,
            },
        };
        Box::pin(async move {
            match next {
                Some(next) => next,
                None => std::future::pending().await,
            }
        })
    }
}

impl PairedLink for Computer {
    fn call(
        &self,
        _: &'static str,
        _: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Vec<u8>, PairedError>> {
        panic!("the fleet watch makes no call")
    }

    fn watch(
        &self,
        module: &'static str,
        method: &'static str,
        params: Vec<u8>,
        _: Duration,
    ) -> PairedFuture<'_, Result<Box<dyn PairedStream>, PairedError>> {
        self.opened.lock().unwrap().push((
            module,
            method,
            serde_json::from_slice(&params).unwrap(),
        ));
        let script = self.scripts.lock().unwrap().pop_front();
        Box::pin(async move {
            match script {
                Some(script) => Ok(Box::new(Stream(script)) as Box<dyn PairedStream>),
                None => Err(PairedError::Failed(PairedFailure::CannotBeReached)),
            }
        })
    }
}

fn script(events: &[Value], end: End) -> Script {
    Script {
        events: events
            .iter()
            .map(|event| event.to_string().into())
            .collect(),
        end,
    }
}

/// What the watch sent, by kind: a notice by its cursor.
fn said(update: &Update) -> String {
    match update {
        Update::Reopened => "reopened".into(),
        Update::Ended => "ended".into(),
        Update::Notice(notice) => format!("notice {}", notice.cursor),
    }
}

/// Follows `computer` with `reopen` until it has sent `count` updates.
async fn followed(computer: Arc<Computer>, reopen: Reopen, count: usize) -> Vec<String> {
    let conn = Conn::Paired {
        fingerprint: "paired-computer".into(),
        link: computer,
        name: None,
    };
    let (tx, mut rx) = mpsc::unbounded_channel();
    let task = tokio::spawn(follow(conn, reopen, tx));
    let mut seen = Vec::new();
    while seen.len() < count {
        seen.push(said(&rx.recv().await.expect("the watch goes on")));
    }
    task.abort();
    seen
}

fn resync(cursor: &str) -> Value {
    batch(
        "resync",
        cursor,
        true,
        vec![row(AGENT, Some(next_view(319)))],
    )
}

/// A paired computer's fleet watch goes to its Prefrontal over its link.
/// Every end, clean or refused or unreadable, says the report ended at
/// once, and the watch opens again from nothing, after a growing pause. A
/// stream that sent bytes this app can't read is not waited on: it may stay
/// open for good.
#[tokio::test(start_paused = true)]
async fn a_paired_fleet_watch_reopens_afresh_after_every_end() {
    let computer = Arc::new(Computer::default());
    computer.scripts.lock().unwrap().extend([
        script(
            &[
                resync("c:1"),
                batch("changes", "c:2", true, vec![json!({"agentId": AGENT})]),
            ],
            End::Clean,
        ),
        script(&[resync("c:3")], End::Refused),
        Script {
            events: [b"not a notice".to_vec()].into(),
            end: End::Open,
        },
        script(&[resync("c:4")], End::Clean),
    ]);
    let started = tokio::time::Instant::now();
    let seen = followed(computer.clone(), Reopen::Afresh, 13).await;
    assert_eq!(
        seen,
        [
            "reopened",
            "notice c:1",
            "notice c:2",
            "ended",
            "reopened",
            "notice c:3",
            "ended",
            "reopened",
            "ended",
            "reopened",
            "notice c:4",
            "ended",
            // The fifth watch finds the computer out of reach.
            "reopened",
        ]
    );
    let opened = computer.opened.lock().unwrap().clone();
    assert_eq!(opened.len(), 5);
    for (module, method, params) in &opened {
        assert_eq!(
            (*module, *method, params),
            ("prefrontal", "fleet.status_watch", &json!({}))
        );
    }
    // Every stream delivered something, so each pause was back to a second.
    assert!(started.elapsed() >= Duration::from_secs(4));
}

/// This computer's own fleet opens again from the last batch it finished,
/// and nothing says its report ended: its rows stay meanwhile.
#[tokio::test(start_paused = true)]
async fn the_local_policy_reopens_from_the_cursor_and_never_ends_the_report() {
    let computer = Arc::new(Computer::default());
    computer.scripts.lock().unwrap().extend([
        script(
            &[resync("c:1"), batch("changes", "c:2", false, vec![])],
            End::Clean,
        ),
        script(&[], End::Open),
    ]);
    let seen = followed(computer.clone(), Reopen::FromCursor, 4).await;
    assert_eq!(seen, ["reopened", "notice c:1", "notice c:2", "reopened"]);
    // The second part of the batch wasn't its last, so the cursor stays on
    // the batch finished before it.
    let opened = computer.opened.lock().unwrap().clone();
    assert_eq!(
        opened
            .iter()
            .map(|(_, _, params)| params)
            .collect::<Vec<_>>(),
        [&json!({}), &json!({"cursor": "c:1"})]
    );
}
