//! How an Athena consult or a spec campaign ran, from Prefrontal's
//! `work.graph`: its steps, such as gathers, seats, aggregators, slices and
//! mason runs, each with its state, model, times and the steps it came after.
//!
//! `work.graph {id}` takes a consult or campaign id as `agent.details` lists
//! it. Prefrontal has no watch for it: the app reads it when the run is shown
//! and, while the run is live, every [`LIVE_EVERY`] while it stays on screen,
//! keeping what it read when `version` has not changed. A node's `parents` may
//! name a step a truncated reply left out; those edges are dropped. Nodes come
//! in start order. A kind or state this app does not know is kept as its word;
//! fields it does not know are ignored. The contract is Agent
//! Coordination's work-graph vectors, pinned at
//! `work-graph-vectors-v1.5`.

use std::time::{Duration, Instant};

use serde_json::Value;

use super::conn::Conn;
use super::{Op, call_options, decode, describe_core};
use crate::work_phase::Phase;

/// How often a live run is read again while it shows.
pub const LIVE_EVERY: Duration = Duration::from_secs(3);

pub use super::context::SessionRef;

/// One step of a run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Opaque and stable across reads.
    pub id: String,
    /// Such as "gather", "seat", "slice" or "execution"; open.
    pub kind: String,
    pub label: String,
    /// "pending", "running", "paused", "delivered", "done", "failed",
    /// "cancelled" or "skipped"; open.
    pub state: String,
    /// Absent means unknown or not yet; never zero.
    pub started: Option<i64>,
    pub ended: Option<i64>,
    /// `provider/model`, when stored.
    pub model: Option<String>,
    /// The effort asked of the model, when stored.
    pub variant: Option<String>,
    pub session: Option<SessionRef>,
    /// The steps this one came after, by id.
    pub parents: Vec<String>,
    /// One short plain line, such as "2 of 2 seats" or "relaunched".
    pub detail: Option<String>,
    /// A reported reason for failure, when the work reply includes one.
    pub failure: Option<String>,
    /// The round, slice or slice check this one ran within, by id, when
    /// Prefrontal says; a chart draws that step as a box holding it. Absent
    /// for a step in none. It may name a step a truncated reply left out.
    pub group: Option<String>,
    /// While its owner holds it paused, which Prefrontal says only of a mason's
    /// run (an execution): when, and why if the owner said.
    pub paused: Option<crate::model::Paused>,
    /// Absent for older workers without recorded run evidence.
    pub run_state: Option<crate::model::RunState>,
    /// Includes a current pause up to the reply's clock, when Prefrontal
    /// knows it.
    pub paused_total_ms: Option<i64>,
}

impl Node {
    pub fn shown_state(&self) -> &str {
        self.run_state
            .as_ref()
            .map_or(self.state.as_str(), |state| state.shown_state(&self.state))
    }
}

/// A run as Prefrontal last served it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Graph {
    pub id: String,
    /// "consult" or "campaign"; open.
    pub kind: String,
    pub title: String,
    pub state: String,
    /// Opaque; changes whenever anything in the run does.
    pub version: String,
    /// In start order.
    pub nodes: Vec<Node>,
    /// How many steps the run has when the reply left some out.
    pub total: Option<u64>,
}

impl Graph {
    /// Whether the run may still change, so it is read again while it shows.
    /// A paused run goes on once its owner lets it.
    pub fn live(&self) -> bool {
        matches!(
            Phase::of(&self.state),
            Phase::Waiting | Phase::Running | Phase::Paused | Phase::Delivered
        )
    }

    /// The run's state as the person should read it. Prefrontal's state follows
    /// the run's phase, which stays "running" while every step that could
    /// run is paused or waits for review, so a running run reads by its
    /// steps: "paused" when none runs and one is paused, "delivered" when
    /// none runs or is paused and one waits for review. A reply that left
    /// steps out keeps Prefrontal's word, since a step it left out may
    /// be running.
    pub fn shown_state(&self) -> &str {
        if Phase::of(&self.state) != Phase::Running || self.total.is_some() {
            return &self.state;
        }
        let any = |phase| {
            self.nodes
                .iter()
                .any(|node| Phase::of(&node.state) == phase)
        };
        if any(Phase::Running) {
            &self.state
        } else if any(Phase::Paused) {
            "paused"
        } else if any(Phase::Delivered) {
            "delivered"
        } else {
            &self.state
        }
    }

    /// The pauses its owner holds on the run's steps, oldest first, while
    /// [`Self::shown_state`] reads "paused".
    pub fn pauses(&self) -> Vec<&crate::model::Paused> {
        if Phase::of(self.shown_state()) != Phase::Paused {
            return Vec::new();
        }
        let mut pauses: Vec<_> = self
            .nodes
            .iter()
            .filter(|node| Phase::of(&node.state) == Phase::Paused)
            .filter_map(|node| node.paused.as_ref())
            .collect();
        pauses.sort_by_key(|paused| paused.at);
        pauses
    }
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key).and_then(Value::as_str).map(str::to_string)
}

/// One node, or why this app cannot read it.
fn node(value: &Value) -> Result<Node, String> {
    let id = text(value, "id").ok_or("a step without its id")?;
    let field = |key: &str| text(value, key).ok_or_else(|| format!("step {id} has no {key}"));
    let session = value.get("session").filter(|s| !s.is_null()).map(|s| {
        SessionRef::registered(s)
            .ok_or_else(|| format!("step {id} has a session this app cannot read"))
    });
    Ok(Node {
        kind: field("kind")?,
        label: field("label")?,
        state: field("state")?,
        started: value.get("startedAtMs").and_then(Value::as_i64),
        ended: value.get("endedAtMs").and_then(Value::as_i64),
        model: text(value, "model"),
        variant: text(value, "variant"),
        session: session.transpose()?,
        parents: value
            .get("parents")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("step {id} has no parents list"))?
            .iter()
            .filter_map(|p| p.as_str().map(str::to_string))
            .collect(),
        detail: text(value, "detail"),
        failure: text(value, "failure").filter(|text| !text.trim().is_empty()),
        group: text(value, "group"),
        paused: value
            .get("pausedAtMs")
            .and_then(Value::as_i64)
            .map(|at| crate::model::Paused {
                at,
                reason: text(value, "pausedReason").filter(|reason| !reason.trim().is_empty()),
            }),
        run_state: value
            .get("runState")
            .map(|state| serde_json::from_value(state.clone()))
            .transpose()
            .map_err(|error| format!("step {id} has an unreadable run state: {error}"))?,
        paused_total_ms: value.get("pausedTotalMs").and_then(Value::as_i64),
        id,
    })
}

/// A `work.graph` reply, with a line for each step this app cannot read.
/// Edges to steps the reply does not hold are dropped.
pub fn graph(reply: &Value) -> Result<(Graph, Vec<String>), String> {
    let field = |key: &str| text(reply, key).ok_or_else(|| format!("a run without its {key}"));
    let mut unreadable = Vec::new();
    let mut nodes = Vec::new();
    for value in reply
        .get("nodes")
        .and_then(Value::as_array)
        .ok_or("a run without its steps")?
    {
        match node(value) {
            Ok(node) => nodes.push(node),
            Err(line) => unreadable.push(line),
        }
    }
    let known: std::collections::HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
    for node in &mut nodes {
        node.parents.retain(|p| known.contains(p));
    }
    let truncated = reply.get("truncated").and_then(Value::as_bool) == Some(true);
    Ok((
        Graph {
            id: field("id")?,
            kind: field("kind")?,
            title: field("title")?,
            state: field("state")?,
            version: field("version")?,
            nodes,
            total: truncated
                .then(|| reply.get("total").and_then(Value::as_u64))
                .flatten(),
        },
        unreadable,
    ))
}

/* --------------------------------------------------------------- follow */

/// The run shown and what the app has read of it.
#[derive(Default)]
pub struct Runs {
    /// The run picked, by its consult or campaign id.
    pub picked: Option<String>,
    /// The step picked in its chart, by node id; none picks the first.
    pub step: Option<String>,
    pub read: Option<Result<Graph, String>>,
    reading: bool,
    /// When the run shown was last asked for.
    asked: Option<Instant>,
}

/// Demand and arrival queues survive switching the run shown in a window.
#[derive(Default)]
pub struct GraphWatches(pub std::collections::HashMap<String, super::SnapshotWatch<Graph>>);

impl Runs {
    /// The view showing run `id`, not read yet.
    pub fn showing(id: &str) -> Self {
        Self {
            picked: Some(id.to_string()),
            ..Self::default()
        }
    }

    /// Whether the run shown may be read now: there is one, no read is under
    /// way, it has not ended, and it was not asked for within [`LIVE_EVERY`].
    pub fn due(&self) -> bool {
        let ended = matches!(&self.read, Some(Ok(graph)) if !graph.live());
        self.picked.is_some()
            && !self.reading
            && !ended
            && !self.asked.is_some_and(|at| at.elapsed() < LIVE_EVERY)
    }

    /// The run to read now, or `None` when there is none, a read is under
    /// way, the run has ended, or it was asked for within [`LIVE_EVERY`].
    /// Records the read as under way.
    pub fn start_read(&mut self) -> Option<String> {
        if !self.due() {
            return None;
        }
        let id = self.picked.clone()?;
        self.reading = true;
        self.asked = Some(Instant::now());
        Some(id)
    }

    /// Applies a read of run `id`. An answer for a run the view has moved
    /// away from is dropped; an unchanged version keeps what was read; a
    /// failure keeps what was read before, and a run never read says why.
    pub fn apply(&mut self, id: &str, result: Result<(Graph, Vec<String>), String>) {
        if self.picked.as_deref() != Some(id) {
            return;
        }
        self.reading = false;
        match result {
            Ok((graph, unreadable)) => {
                for line in unreadable {
                    log_line!("runs: skipped {line}");
                }
                if !matches!(&self.read, Some(Ok(held)) if held.version == graph.version) {
                    self.read = Some(Ok(graph));
                }
            }
            Err(reason) => {
                log_line!("runs: {id}: {reason}");
                if !matches!(self.read, Some(Ok(_))) {
                    self.read = Some(Err(reason));
                }
            }
        }
    }

    /// Watch bodies and read replies reach the same run application path.
    pub fn apply_event(&mut self, id: &str, event: super::SnapshotEvent<Graph>) {
        use super::SnapshotEvent;
        let reading = self.reading;
        let explicit = matches!(&event, SnapshotEvent::Read(_));
        match event {
            SnapshotEvent::Read(result) | SnapshotEvent::HintRead(_, _, result) => {
                self.apply(id, result)
            }
            SnapshotEvent::Notice(graph, unreadable)
            | SnapshotEvent::Versioned(_, graph, unreadable, _) => {
                self.apply(id, Ok((graph, unreadable)))
            }
            SnapshotEvent::Down(Some(reason)) | SnapshotEvent::WatchDown(_, Some(reason)) => {
                log_line!("runs: the watch ended: {reason}")
            }
            _ => {}
        }
        if !explicit {
            self.reading = reading;
        }
    }

    /// The step picked, or the run's first, while the run has been read.
    pub fn picked_step(&self) -> Option<&Node> {
        let graph = self.read.as_ref()?.as_ref().ok()?;
        match &self.step {
            Some(id) => graph
                .nodes
                .iter()
                .find(|n| n.id == *id)
                .or(graph.nodes.first()),
            None => graph.nodes.first(),
        }
    }
}

/// Reads run `id` from Prefrontal.
pub async fn fetch(conn: &Conn, id: String) -> Result<(Graph, Vec<String>), String> {
    let params = watch_params(&id);

    match conn.call(Op::CoreWorkGraph, &params, call_options()).await {
        Ok(bytes) => decode_graph(&bytes),
        Err(error) => Err(describe_core(&error, "the run chart", false)),
    }
}

pub fn watch_params(id: &str) -> Value {
    serde_json::json!({ "id": id })
}

pub fn decode_graph(bytes: &[u8]) -> Result<(Graph, Vec<String>), String> {
    decode::<Value>(bytes)
        .map_err(|error| format!("a run this app cannot read: {error}"))
        .and_then(|reply| graph(&reply))
}

#[cfg(any(test, feature = "test-support"))]
pub mod tests {
    use super::*;

    #[test]
    fn worker_execution_failure_survives_old_run_evidence() {
        let reply = serde_json::json!({"result": {
            "id": "run", "kind": "campaign", "title": "Review", "version": "1", "state": "error",
            "nodes": [{"id": "step", "kind": "execution", "label": "Check", "state": "error",
                       "parents": [], "failure": "The model refused.",
                       "runState": {"state": "waiting", "sinceMs": 5}}]
        }});
        let (graph, unreadable) = decode_graph(&serde_json::to_vec(&reply).unwrap()).unwrap();
        assert!(unreadable.is_empty());
        assert!(!graph.live());
        let step = &graph.nodes[0];
        assert_eq!(Phase::of(step.shown_state()), Phase::Failed);
        assert_eq!(step.failure.as_deref(), Some("The model refused."));
    }

    /// The run in Prefrontal's `work-graph-v1` sample `name`, as served.
    pub fn sample(name: &str) -> Graph {
        let text = match name {
            "live-consult" => fixture!("work-graph-v1/live-consult.json"),
            "multi-round-consult" => {
                fixture!("work-graph-v1/multi-round-consult.json")
            }
            "partitioned-consult" => {
                fixture!("work-graph-v1/partitioned-consult.json")
            }
            "campaign-slices-masons" => {
                fixture!("work-graph-v1/campaign-slices-masons.json")
            }
            "retried-gather-consult" => {
                fixture!("work-graph-v1/retried-gather-consult.json")
            }
            "replaced-steps-campaign" => {
                fixture!("work-graph-v1/replaced-steps-campaign.json")
            }
            "grouped-rounds-and-retries" => {
                fixture!("work-graph-v1/grouped-rounds-and-retries.json")
            }
            "truncated-round-group" => {
                fixture!("work-graph-v1/truncated-round-group.json")
            }
            "paused-campaign" => fixture!("work-graph-v1/paused-campaign.json"),
            "run-state-running" => fixture!("work-graph-v1/run-state-running.json"),
            "run-state-research" => fixture!("work-graph-v1/run-state-research.json"),
            "run-state-answer" => fixture!("work-graph-v1/run-state-answer.json"),
            "delivered-revived-slice" => {
                fixture!("work-graph-v1/delivered-revived-slice.json")
            }
            other => panic!("no sample {other}"),
        };
        let exchange: Value = serde_json::from_str(text).unwrap();
        let (graph, unreadable) = super::graph(
            &decode::<Value>(&serde_json::to_vec(&exchange["reply"]).unwrap()).unwrap(),
        )
        .unwrap();
        assert!(unreadable.is_empty(), "{unreadable:?}");
        graph
    }

    #[test]
    fn all_work_graph_vectors_decode() {
        let folder =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/work-graph-v1");
        let names: Vec<_> = fixture!("work-graph-v1/SHA256SUMS")
            .lines()
            .map(|line| line.split_whitespace().nth(1).unwrap())
            .collect();
        assert_eq!(names.len(), 19);
        for name in names {
            let exchange: Value =
                serde_json::from_slice(&std::fs::read(folder.join(name)).unwrap()).unwrap();
            let reply = &exchange["reply"];
            if name.starts_with("refused-") {
                assert!(reply["code"].is_string(), "{name}");
                continue;
            }
            let decoded = decode::<Value>(&serde_json::to_vec(reply).unwrap()).unwrap();
            let (read, unreadable) =
                graph(&decoded).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(unreadable.is_empty(), "{name}: {unreadable:?}");
            assert!(!read.nodes.is_empty(), "{name}");
        }
    }

    #[test]
    fn worker_nodes_keep_run_evidence_and_pause_totals() {
        for (name, state, reason) in [
            ("run-state-running", "running", None),
            ("run-state-research", "waiting", Some("research")),
            ("run-state-answer", "waiting", Some("answer")),
            ("paused-campaign", "paused", None),
        ] {
            let graph = sample(name);
            let node = graph
                .nodes
                .iter()
                .find(|node| node.run_state.is_some())
                .unwrap();
            let run = node.run_state.as_ref().unwrap();
            assert_eq!(run.state, state);
            assert_eq!(node.shown_state(), state);
            assert_eq!(
                run.since_ms,
                if state == "paused" {
                    1_800_000_025_000
                } else {
                    1_800_000_020_000
                }
            );
            assert_eq!(run.waiting_on.as_deref(), reason);
            assert_eq!(
                node.paused_total_ms,
                Some(if state == "paused" { 76_000 } else { 0 })
            );
        }
        let legacy = sample("live-consult");
        assert!(legacy.nodes.iter().all(|node| node.run_state.is_none()));
        let mut row = serde_json::json!({"id":"step", "kind":"execution", "label":"Work", "state":"running", "parents":[]});
        for malformed in [
            serde_json::json!({"state":"waiting"}),
            serde_json::json!({"sinceMs":600}),
        ] {
            row["runState"] = malformed;
            assert!(node(&row).is_err());
        }
    }

    /// A mason's run its owner paused reads as paused, with when and why,
    /// and keeps its session so its transcript still opens; the slice it
    /// runs in reads as paused too, and the run is still read while shown.
    #[test]
    fn a_paused_mason_run_says_when_and_why() {
        let graph = sample("paused-campaign");
        let paused: Vec<&Node> = graph.nodes.iter().filter(|n| n.paused.is_some()).collect();
        assert_eq!(paused.len(), 1, "only the paused run names a pause");
        let run = paused[0];
        assert_eq!(
            (run.kind.as_str(), run.state.as_str()),
            ("execution", "paused")
        );
        assert_eq!(
            run.paused,
            Some(crate::model::Paused {
                at: 1_800_000_025_000,
                reason: Some("Review the routing switch before continuing".into()),
            })
        );
        assert!(run.session.is_some(), "its transcript still opens");
        let slice = graph
            .nodes
            .iter()
            .find(|n| Some(&n.id) == run.group.as_ref())
            .unwrap();
        assert_eq!(slice.state, "paused");
        assert!(
            slice.paused.is_none(),
            "Prefrontal names a pause only on the run"
        );
        assert!(graph.live());
    }

    /// Prefrontal keeps a campaign "running" through its phase while its only
    /// live step is paused or waits for review; the run reads by its steps
    /// then, and still reads "running" while any step runs.
    #[test]
    fn a_running_run_whose_steps_are_held_reads_by_its_steps() {
        let paused = sample("paused-campaign");
        assert_eq!(paused.state, "running");
        assert_eq!(paused.shown_state(), "paused");
        let pauses = paused.pauses();
        assert_eq!(pauses.len(), 1);
        assert_eq!(
            pauses[0].reason.as_deref(),
            Some("Review the routing switch before continuing")
        );
        let delivered = sample("delivered-revived-slice");
        assert_eq!(delivered.shown_state(), "delivered");
        assert!(delivered.pauses().is_empty());
        let working = sample("campaign-slices-masons");
        assert!(working.nodes.iter().any(|n| n.state == "running"));
        assert_eq!(working.shown_state(), "running");
        // A reply that left steps out keeps Prefrontal's word.
        let mut cut = sample("paused-campaign");
        cut.total = Some(cut.nodes.len() as u64 + 5);
        assert_eq!(cut.shown_state(), "running");
    }

    #[test]
    fn a_run_reads_its_steps_in_start_order_with_their_sessions() {
        let exchange: Value =
            serde_json::from_str(fixture!("work-graph-v1/live-consult.json")).unwrap();
        assert_eq!(exchange["request"]["method"], Op::CoreWorkGraph.name());
        let graph = sample("live-consult");
        assert_eq!(
            (graph.kind.as_str(), graph.state.as_str()),
            ("consult", "running")
        );
        assert!(graph.live() && graph.total.is_none());
        let seats: Vec<(&str, &str)> = graph
            .nodes
            .iter()
            .filter(|n| n.kind == "seat")
            .map(|n| (n.label.as_str(), n.state.as_str()))
            .collect();
        assert_eq!(
            seats[..3],
            [
                ("Seat 1", "done"),
                ("Seat 2", "running"),
                ("Seat 3", "failed")
            ]
        );
        let gather = graph.nodes.iter().find(|n| n.kind == "gather").unwrap();
        assert_eq!(
            gather.session.as_ref().map(|s| s.runner.as_str()),
            Some("broca")
        );
        let classify = &graph.nodes[0];
        assert_eq!(
            (classify.session.as_ref(), classify.parents.len()),
            (None, 0),
            "classify ran in no session and has no parents"
        );
        // A failed seat's retry is its own step under the same parent.
        let retry = graph
            .nodes
            .iter()
            .find(|n| n.label.ends_with("attempt 2"))
            .unwrap();
        let first = graph.nodes.iter().find(|n| n.label == "Seat 3").unwrap();
        assert_eq!(retry.parents, first.parents);
        assert_eq!(first.detail.as_deref(), Some("failed: provider refused"));
    }

    #[test]
    fn an_edge_to_a_step_the_reply_left_out_is_dropped() {
        let reply = serde_json::json!({
            "id": "ct_x", "kind": "consult", "title": "T", "state": "done", "version": "v1",
            "truncated": true, "total": 1200,
            "nodes": [
                { "id": "a", "kind": "gather", "label": "Gather", "state": "done", "parents": ["gone"], "session": null },
                { "id": "b", "kind": "seat", "label": "Seat 1", "state": "done", "parents": ["a", "gone"], "session": null },
                { "id": "c", "kind": "seat", "state": "done", "parents": [] }
            ]
        });
        let (graph, unreadable) = graph(&reply).unwrap();
        assert_eq!(graph.total, Some(1200));
        assert_eq!(graph.nodes[0].parents, Vec::<String>::new());
        assert_eq!(graph.nodes[1].parents, ["a"]);
        assert_eq!(
            unreadable.len(),
            1,
            "a step without its label is left out, the rest kept"
        );
    }
}
