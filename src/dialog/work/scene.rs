//! Sample transcripts, session facts and context replies, drawn without the daemon.

use alfonso_core::{
    context_parts::{Body, EntryBody, Part, Row},
    model::{Source, Work},
    panes::work_side::SideTab,
    wire::{
        context, plan_view, session_facts,
        transcript::{self, Key},
        work_row,
    },
};
use serde_json::{Value, json};

use super::open;
use crate::{source::chat_list::Sample, state::App, views::Component};

pub(crate) const FIRST: &str = "alfonso:reading-the-plan";
pub(crate) const SECOND: &str = "alfonso:checking-the-source";

pub(crate) fn retries_item() -> Work {
    let capture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/work-row-v1/sidekick-task-retries.json"
    ))
    .expect("pinned work row capture");
    let work_row::Outcome::Found(found) =
        work_row::reply(Ok(serde_json::to_vec(&capture["reply"]).unwrap()))
    else {
        panic!("the recorded sidekick work row should open");
    };
    found.work
}

pub(crate) fn retries(s: &mut App) {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    s.model.source = Source::Live;
    s.show_pane_alone(agent.clone(), Component::Work);
    let item = retries_item();
    s.model.work.insert(agent.clone(), vec![item.clone()]);
    s.work_side.set_open(false);
    open(s, s.windows.first_id(), &agent, &item);
}

/// Supplies two distinct session recordings and matching work rows to a disconnected window.
pub(crate) fn seed(s: &mut App, long: bool) -> String {
    let agent = crate::rail::order(&s.model, None)[0].id.clone();
    s.model.source = Source::Live;
    s.show_pane_alone(agent.clone(), Component::Work);
    let title = if long {
        "StudyTheWayTheRecordedTranscriptAndItsContextLookWhenALongTitleHasNoSpaces".repeat(5)
    } else {
        "Check the plan and run the tests".into()
    };
    let task = |short: &str| {
        if long {
            short.replace(' ', "").repeat(25)
        } else {
            short.to_owned()
        }
    };
    let model = if long {
        "provider-with-a-very-long-name/modelWithAnUnbrokenName".repeat(10)
    } else {
        "openai/gpt-6.1-sol".into()
    };
    let started = s.model.now - 247_000;
    let rows: Vec<Work> = serde_json::from_value(json!([
        {"id":"mason-1","type":"Mason","title":title,"state":"running","at":started,
            "started_at":started,"session":{"runner":"broca","harness":"broca","session":FIRST},"model":model},
        {"id":"sidekick-1","type":"Sidekick","title":"Read the plan and the source independently","state":"done","at":started,
            "started_at":started,"ended_at":started+42_000,"executions":[
                {"session":FIRST,"runner":"broca","harness":"broca","label":task("Read the plan"),"run_ids":[]},
                {"session":SECOND,"runner":"broca","harness":"broca","label":task("Check the source"),"run_ids":[]}
            ]},
        {"id":"consult-1","type":"Athena","title":"Consult on the result","state":"done","run":"consult-run",
            "executions":[{"session":FIRST,"runner":"broca","harness":"broca","run_ids":[]}]},
        {"id":"campaign-1","type":"Spec","title":"Review the rollout","state":"done","run":"campaign-run",
            "executions":[{"session":SECOND,"runner":"broca","harness":"broca","run_ids":[]}]}
    ])).expect("the example rows have the list's shape");
    s.model.work.insert(agent.clone(), rows);
    for (session, bytes) in [
        (
            FIRST,
            include_bytes!("../../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json")
                .as_slice(),
        ),
        (
            SECOND,
            include_bytes!("../../../fixtures/phone-reader-runner-entry-v1/01-newest-page.json")
                .as_slice(),
        ),
    ] {
        let key: Key = ("broca".into(), session.into());
        let page = serde_json::from_slice(bytes).expect("pinned transcript page");
        crate::panes::step_log::scene::hold(s, &key, &page);
    }
    agent
}

const FAILED_TITLE: &str = "Review the changes and run the checks";
pub(crate) const FAILURE: &str =
    "The model refused the request. The worker couldn’t continue.\nNo changes were made.";

pub(crate) fn worker_endings(s: &mut App) -> String {
    let agent = seed(s, false);
    let rows = s.model.work.get_mut(&agent).unwrap();
    let first = &mut rows[0];
    first.title = FAILED_TITLE.into();
    first.state = "error".into();
    first.failure = Some(FAILURE.into());
    first.ended_at = first.started_at.map(|at| at + 17_000);
    first.at = first.ended_at;
    let failed = first.clone();
    let stopped = Work {
        id: "mason-2".into(),
        title: "CompareObservatoryReadingsFromEveryWeatherStationAlongTheNorthernRidgeBeforeTheMaintenanceWindow".into(),
        state: "interrupt".into(),
        failure: None,
        ..failed.clone()
    };
    let finished = Work {
        id: "mason-3".into(),
        title: "Check the backup".into(),
        state: "completed".into(),
        failure: None,
        ..failed.clone()
    };
    *rows = vec![failed, stopped, finished];
    agent
}

pub(crate) fn endings_list(s: &mut App) {
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    worker_endings(s);
}

pub(crate) fn failed(s: &mut App) {
    s.pick_theme(alfonso_core::appearance::Theme::Light);
    show(s, "failed");
}

pub(crate) fn show(s: &mut App, scene: &str) {
    let long = matches!(scene, "long" | "tasks-long");
    let agent = if scene == "failed" {
        worker_endings(s)
    } else {
        seed(s, long)
    };
    let row = usize::from(matches!(scene, "tasks" | "tasks-long"));
    let item = s.model.work[&agent][row].clone();
    let key = item.tasks().first().unwrap().key.clone();
    let raw = include_bytes!(
        "../../../fixtures/phone-reader-broca-completion-v1/01-old-session-details.json"
    );
    let mut facts = session_facts::facts(raw).expect("pinned session facts");
    if long {
        let words = "LongModelNameWithNoSpaces".repeat(18);
        if let Some(model) = &mut facts.model {
            model.provider = Some(words.clone());
            model.model = words.clone();
            model.variant = Some(words);
        }
    }
    let facts = if scene == "tasks-long" {
        Err(session_facts::Failure::Other(
            "The session could not be read. ".to_owned() + &"LongReasonWithNoSpaces".repeat(23),
        ))
    } else if scene == "unlocking" {
        Err(session_facts::Failure::Unlocking {
            words: transcript::Unlocking::KeyUnavailable.words(sentences::Language::English),
            cause: transcript::Unlocking::KeyUnavailable,
            message: "The sample chat's key is still loading".into(),
        })
    } else {
        Ok(facts)
    };
    s.data.work_facts.apply(&key, facts);
    let raw: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/mc-app-read-samples-v26/token-breakdown-long.json"
    ))
    .expect("pinned context reply");
    let bytes = serde_json::to_vec(&raw["response"]["result"]).unwrap();
    let mut breakdown = context::breakdown(&bytes).expect("pinned breakdown");
    if long && let Some(largest) = breakdown.parts.iter_mut().max_by_key(|part| part.tokens) {
        largest.part = "BreakdownKindWithNoSpaces".repeat(15);
    }
    let session = context::SessionRef {
        harness: key.0.clone(),
        runner: key.0,
        session: key.1,
    };
    s.data.work_breakdowns.set_asked(&session);
    s.data.work_breakdowns.apply(&session, Ok(breakdown));
    s.work_side.tab = if scene == "steps" {
        SideTab::Steps
    } else {
        SideTab::Details
    };
    s.work_side.set_open(scene != "closed");
    open(s, s.windows.first_id(), &agent, &item);
}

pub(crate) fn worker_actions(s: &mut App, paused: bool, review: bool) {
    show(s, "details");
    if paused {
        for work in s
            .model
            .work
            .values_mut()
            .flatten()
            .filter(|work| work.id == "mason-1")
        {
            work.state = "paused".into();
        }
    }
    let bytes: &[u8] = if paused {
        include_bytes!("../../../fixtures/worker-control-v1/paused.json")
    } else {
        include_bytes!("../../../fixtures/worker-control-v1/running-with-loss.json")
    };
    let case: Value = serde_json::from_slice(bytes).unwrap();
    let status = alfonso_core::wire::worker_control::read_control_state(
        case["request"]["params"]["worker"].as_str().unwrap(),
        &serde_json::to_vec(&case["reply"]).unwrap(),
    )
    .unwrap();
    let which = s.windows.first_id();
    let Some(crate::dialog::Dialog::Work(opened)) = &mut *s.windows.get_mut(which).dialog else {
        panic!("the sample worker should open");
    };
    if paused {
        opened.work.facts.state = "paused".into();
    }
    opened.controls = Some(super::controls::Preview::sample(status, review));
}

pub(crate) fn steps_preview(s: &mut App) {
    show(s, "steps");
    let key = ("broca".into(), FIRST.into());
    crate::panes::step_log::scene::stage_preview(s, super::PANE, &key, "a3");
}

pub(crate) fn addressee(s: &mut App) {
    if !s.sample() {
        return;
    }
    let agent = s
        .model
        .agents
        .iter()
        .find(|a| a.name == "Alma")
        .unwrap()
        .id
        .clone();
    let key = ("broca".into(), "alfonso:reviewing-the-checks".into());
    let at = s.model.now - 90_000;
    let item: Work = serde_json::from_value(json!({
        "id": "mason-review", "type": "Mason", "title": "Review the changes and run the checks",
        "state": "done", "at": at, "session": {"runner":"broca", "harness":key.0, "session":key.1}
    }))
    .unwrap();
    s.show_pane_alone(agent.clone(), Component::Work);
    s.model.work.insert(agent.clone(), vec![item.clone()]);

    let page = json!({"result": {"messages": [
        {"messageId": "carried", "ordinal": 1, "role": "user", "createdAtMs": at,
         "speaksFor": {"agentId": agent}, "parts": [{"type": "text",
         "text": "An independent audit of your commit found three problems. Please check the error paths before you finish."}]},
        {"messageId": "woken", "ordinal": 2, "role": "user", "createdAtMs": at + 60_000,
         "notice": {"sender": "prefrontal-core", "deliveredAs": "idle_start"},
         "parts": [{"type": "injected", "text": "Inbox: 1 notice."}]}
    ]}});
    let wakes = json!({"result": {"messages": {"woken": {"items": [
        {"kind": "peer_message", "refs": {"id": "pm_review"}, "at": at + 60_000,
         "from": {"agent_id": agent}, "excerpt": "The notes are ready. Please include the failing test in your report."}
    ]}}}});
    let mut list = Sample::of_page(&page);
    list.knows(&wakes);
    s.data.hold_chat_list(&key, &list);

    s.work_side.set_open(false);
    assert!(open(s, s.windows.first_id(), &agent, &item));
}

pub(crate) fn recorded_part(row: Row) -> Part {
    let reply =
        include_bytes!("../../../fixtures/phone-reader-request-context-v1/08-broca-applied.json");
    plan_view::part(&plan_view::view(reply).expect("pinned runner plan"), row).unwrap()
}

pub(crate) fn long_recorded_part(row: Row) -> Part {
    let mut part = recorded_part(row);
    if let Body::Entries(entries) = &mut part.body {
        for entry in entries {
            entry.name = "LongToolNameWithNoSpaces".repeat(12);
            if let EntryBody::Tool(tool) = &mut entry.body {
                tool.provider = Some("LongProviderNameWithNoSpaces".repeat(8));
                for param in &mut tool.params {
                    param.name = "LongParameterNameWithNoSpaces".repeat(5);
                }
            }
        }
        part.notes.push("LongReasonWithNoSpaces".repeat(12));
    }
    part
}

pub(crate) fn context_part(s: &mut App, row: Row, long: bool) {
    show(s, if long { "long" } else { "details" });
    let worker = super::opened(s, s.windows.first_id())
        .and_then(super::Opened::worker)
        .unwrap();
    let part = if long {
        long_recorded_part(row)
    } else {
        recorded_part(row)
    };
    let session = worker.context_session();
    crate::dialog::context_part::stage(
        s,
        s.windows.first_id(),
        worker.name,
        session,
        part,
        super::PANE,
    );
}

/// A Mason's transcript, read from Clio's Delegated work, whose recorded
/// calls file two asks. A worker's question goes to the Alfonso that
/// launched it, so its rows read "Asked Clio", never "Asked you".
pub(crate) fn worker_ask(s: &mut App) {
    if !s.sample() {
        return;
    }
    let agent = s
        .model
        .agents
        .iter()
        .find(|a| a.name == "Clio")
        .unwrap()
        .id
        .clone();
    let key: Key = ("broca".into(), "alfonso:asking-before-the-release".into());
    let item: Work = serde_json::from_value(json!({
        "id": "mason-release", "type": "Mason", "title": "Prepare the release notes",
        "state": "done", "at": s.model.now - 90_000,
        "session": {"runner": "broca", "harness": key.0, "session": key.1}
    }))
    .unwrap();
    s.show_pane_alone(agent.clone(), Component::Work);
    s.model.work.insert(agent.clone(), vec![item.clone()]);
    // The recorded messages hold two asks a worker filed.
    let page: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/phone-reader-simple-v8/01-newest-page.json"
    ))
    .expect("pinned transcript page");
    s.data.hold_chat_list(&key, &Sample::of_page(&page));
    s.work_side.set_open(false);
    assert!(open(s, s.windows.first_id(), &agent, &item));
}
