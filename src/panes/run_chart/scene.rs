//! Pinned run replies for drawing the chart without a connection to the daemon.

use alfonso_core::model::Work;
use alfonso_core::wire::graph::{self, Graph};
use alfonso_core::wire::session_facts::{self, SessionFacts};
use alfonso_core::wire::transcript::{self, Update};

use super::*;
use crate::views::Component;

const CAMPAIGN: &str = include_str!("../../../fixtures/work-graph-v1/campaign-slices-masons.json");
const PAGES: [&[u8]; 2] = [
    include_bytes!("../../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json"),
    include_bytes!("../../../fixtures/phone-reader-runner-entry-v1/01-newest-page.json"),
];

pub(crate) const SCENES: &[crate::Scene] = &[
    ("run-chart-seat-details", |s| show(s, "seat-details")),
    ("run-chart-seat-steps", |s| show(s, "seat-steps")),
    ("run-chart-mint", |s| show(s, "mint")),
];

pub(super) fn seat_facts() -> SessionFacts {
    session_facts::facts(include_bytes!(
        "../../../fixtures/phone-reader-broca-completion-v1/01-old-session-details.json"
    ))
    .expect("pinned session facts")
}

pub(super) fn decode(fixture: &str) -> Graph {
    let reply = crate::pinned_reply(fixture);
    let (graph, unreadable) = graph::decode_graph(&serde_json::to_vec(&reply).unwrap()).unwrap();
    assert!(unreadable.is_empty());
    graph
}

pub(super) fn campaign() -> Graph {
    decode(CAMPAIGN)
}

pub(super) fn work(s: &mut App, graph: &Graph, title: &str) -> (String, u64) {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    let item: Work = serde_json::from_value(serde_json::json!({
        "id": graph.id, "type": "Spec", "title": title, "state": graph.state,
        "run": graph.id,
    }))
    .unwrap();
    let items = s.model.work.entry(agent.clone()).or_default();
    items.insert(0, item);
    s.show_pane_alone(agent.clone(), Component::Work);
    (agent, s.windows.scene().view.root.panes()[0].0)
}

/// Pairs the campaign's first two recorded session keys with different pinned transcript pages.
pub(super) fn pages(s: &mut App, graph: &Graph) {
    for (session, bytes) in graph
        .nodes
        .iter()
        .filter_map(|node| node.session.as_ref())
        .zip(PAGES)
    {
        let key = session.chat_key();
        let page = transcript::page(bytes).expect("pinned transcript page");
        s.data.transcripts.acquire(&key, false);
        s.data.transcripts.apply_update(&key, 0, Update::Page(page));
    }
}

pub(crate) fn show(s: &mut App, which: &str) {
    if !s.sample() {
        return;
    }
    let mut graph = campaign();
    let long = "ReroutingTranscriptsAndFrozenConfigurationFilesAcrossAllThePlacesTheyCanBeRead";
    let title = if which == "long" {
        format!("{long} {long} {long}")
    } else {
        graph.title.clone()
    };
    let (agent, _) = work(s, &graph, &title);
    pages(s, &graph);
    let id = graph.id.clone();
    install(s, s.windows.first_id(), &id, &agent, &title);
    if which == "zoom" {
        opened(s, s.windows.first_id()).unwrap().opening_zoom = Some(rules::STEP);
    }
    let picked = match which {
        "session" => graph.nodes.iter().find(|n| n.session.is_some()),
        "facts" => graph.nodes.iter().find(|n| n.kind == "decision"),
        "seat-details" | "seat-steps" => graph
            .nodes
            .iter()
            .find(|n| n.kind == "seat" && n.session.is_some()),
        "mint" => graph.nodes.iter().find(|n| n.label == "Mint"),
        "long" => {
            for step in &mut graph.nodes {
                step.label = format!("{} {long}", step.label);
                step.detail = Some(format!("{long}: {long} {long}"));
                step.model = Some(format!("{long}/{long}"));
            }
            graph.nodes.iter().find(|n| n.session.is_some())
        }
        _ => None,
    };
    if matches!(which, "seat-details" | "seat-steps")
        && let Some(session) = picked.and_then(|node| node.session.as_ref())
    {
        let key = session.chat_key();
        s.data.work_facts.apply(&key, Ok(seat_facts()));
    }
    if which == "seat-steps" {
        s.work_side.tab = SideTab::Steps;
    }
    let picked = picked.map(|node| node.id.clone());
    let read = &mut s.data.run_chart.as_mut().unwrap().runs;
    read.apply(&id, Ok((graph, Vec::new())));
    read.step = picked;
}

/// Opens the first step on the chart's Steps side over the chart, as Down
/// and then Return on that side do.
pub(crate) fn open_first_step(s: &mut App) {
    let Some(Dialog::RunChart(opened)) = &*s.windows.scene().dialog else {
        return;
    };
    let Some(worker) = opened.worker(s) else {
        return;
    };
    step_log::scene::open_first(s, READER_PANE, &worker.key, &worker.name);
}
