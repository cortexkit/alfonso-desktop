//! Pictures of the Flows tab with copies running for the Alfonso. The
//! configuration is Prefrontal's pinned `agent-configuration-v1.8`
//! `default_head_configuration`: two automatic kinds, each claiming one
//! copy, and eight this computer can't serve. The copies are Basal's pinned
//! `flows-phone-v1` overview rows and the persona list is the pinned
//! `persona-flows-v1` list, rewritten here so the three reads speak of the
//! same Alfonso and persona: every `agent_phone_owner` (and the list's
//! `agent_id`) becomes the scene's Alfonso, the persona becomes the
//! configuration's `swe-head`, the board and docs copies take the ids the
//! configuration claims, and the list declares those two kinds as it
//! declares `sample-calendar`. The window tests replay the same reads.
//! Nothing is read or sent.

use rune::Tx;
use serde_json::{Value, json};

use super::Opened;
use super::flows::{Group, Section, copy_part, group_part, section_part};
use super::scenes::{opened, templates};
use crate::shown::Shown;
use crate::state::App;

const CONFIGURATIONS: &str =
    include_str!("../../../fixtures/agent-configuration-v1.8/samples.json");
const LIST: &str = include_str!("../../../fixtures/persona-flows-v1/list.json");
const BY_PERSONA: &str =
    include_str!("../../../fixtures/flows-phone-v1/overview-managed-by-persona.json");
const DOCS: &str =
    include_str!("../../../fixtures/flows-phone-v1/overview-own-docs-proposals.json");
const CRON: &str = include_str!("../../../fixtures/flows-phone-v1/overview-own-cron.json");
const KEEPER: &str =
    include_str!("../../../fixtures/flows-phone-v1/overview-managed-by-module.json");
const PAUSED: &str = include_str!("../../../fixtures/flows-phone-v1/overview-persona-off.json");
const REMINDER: &str = include_str!("../../../fixtures/flows-phone-v1/overview-own-remind-at.json");

/// The Alfonso the pinned overviews and the pinned list were recorded for.
const RECORDED: &str = "agent_phone_owner";
/// The persona the v1.8 configuration names.
const PERSONA: &str = "swe-head";
/// The copy ids `default_head_configuration` claims for its two automatic
/// kinds.
pub(crate) const BOARD_COPY: &str = "board-tidy_5439ff4579b8eead";
pub(crate) const DOCS_COPY: &str = "sample-docs-proposals-copy";

/// The pinned `default_head_configuration` reply.
pub(crate) fn configuration_reply() -> Value {
    let samples: Value = serde_json::from_str(CONFIGURATIONS).expect("the pinned samples read");
    samples["default_head_configuration"]["reply"].clone()
}

/// `value` with every string that names the recorded Alfonso naming
/// `agent` instead.
fn for_agent(value: &mut Value, agent: &str) {
    match value {
        Value::String(text) if text == RECORDED => *text = agent.to_owned(),
        Value::Array(items) => items.iter_mut().for_each(|item| for_agent(item, agent)),
        Value::Object(fields) => fields
            .values_mut()
            .for_each(|field| for_agent(field, agent)),
        _ => {}
    }
}

/// The flows of a pinned overview, as recorded.
fn rows(sample: &str) -> Vec<Value> {
    let sample: Value = serde_json::from_str(sample).expect("a pinned overview");
    sample.get("result").unwrap_or(&sample)["flows"]
        .as_array()
        .expect("its flows")
        .clone()
}

/// The copies for `agent`: `extra` custom schedules first, each with an id
/// of its own, then the board copy the persona keeps, the docs proposals
/// copy, a custom schedule, Magic Context's own copy, one its owner paused
/// and a reminder, bound to the configuration's persona.
pub(crate) fn copies_flows(agent: &str, extra: usize) -> Vec<Value> {
    let mut board = rows(BY_PERSONA).remove(0);
    board["flow_id"] = json!(BOARD_COPY);
    board["persona"]["id"] = json!(PERSONA);
    board["managed_by"]["persona_id"] = json!(PERSONA);
    let mut docs = rows(DOCS).remove(0);
    docs["flow_id"] = json!(DOCS_COPY);
    let mut reminder = rows(REMINDER).remove(0);
    reminder["persona"]["id"] = json!(PERSONA);
    let cron = rows(CRON).remove(0);
    let more = (0..extra).map(|at| {
        let mut flow = cron.clone();
        flow["flow_id"] = json!(format!("phone-own-cron-{at}"));
        flow
    });
    let mut flows: Vec<Value> = more
        .chain([
            board,
            docs,
            cron.clone(),
            rows(KEEPER).remove(0),
            rows(PAUSED).remove(0),
            reminder,
        ])
        .collect();
    for flow in &mut flows {
        for_agent(flow, agent);
    }
    flows
}

/// Basal's overview reply listing `flows`, read at the pinned overviews'
/// time.
pub(crate) fn overview_reply(flows: Vec<Value>) -> Value {
    let as_of =
        serde_json::from_str::<Value>(BY_PERSONA).expect("a pinned overview")["as_of_ms"].clone();
    json!({"result": {"as_of_ms": as_of, "flows": flows, "removed_count": 0}})
}

/// The pinned persona list, read for `agent` and the configuration's
/// persona, declaring the two automatic kinds with the copies the
/// configuration claims.
pub(crate) fn list_reply(agent: &str) -> Value {
    let vector: Value = serde_json::from_str(LIST).expect("the pinned list");
    let mut reply = vector["reply"].clone();
    reply["result"]["agent_id"] = json!(agent);
    reply["result"]["persona"]["id"] = json!(PERSONA);
    let flows = reply["result"]["flows"].as_array_mut().expect("its flows");
    let calendar = flows
        .iter()
        .find(|row| row["package"] == "sample-calendar")
        .expect("the calendar declaration")
        .clone();
    for (package, id) in [("board-tidy", BOARD_COPY), ("docs-proposals", DOCS_COPY)] {
        let mut row = calendar.clone();
        row["package"] = json!(package);
        row["flow_ids"] = json!([id]);
        flows.push(row);
    }
    reply
}

/// The page on its Flows tab for the scene's Alfonso, with the reads above
/// held as the app would hold their answers.
fn page(s: &mut App) -> String {
    crate::dialog::details::scenes::start(s, false, false);
    let id = crate::dialog::agent_scenes::agent(s, true);
    let read = alfonso_core::wire::agent_configuration::configuration(
        &serde_json::to_vec(&configuration_reply()).unwrap(),
    )
    .expect("the pinned configuration decodes");
    opened(s).take_read(&read);
    Shown::apply(&mut s.data.configurations, |held| {
        held.set(&id, Ok(read));
        true
    });
    crate::dialog::persona_config::scenes::on_tab(
        s,
        &id,
        alfonso_core::panes::persona_config::Tab::Tools,
        &mut Tx::default(),
    );
    hold_reads(s, &id, 0);
    super::scenes::show(s, alfonso_core::panes::persona_config::Tab::Flows);
    id
}

/// Holds Basal's templates, the overview of the copies with `extra` more
/// custom schedules before them, and the persona list for `agent`, as the
/// app holds their answers: the list as the answer to a read it began.
pub(crate) fn hold_reads(s: &mut App, agent: &str, extra: usize) {
    templates(s);
    let (overview, _) =
        alfonso_core::wire::flows::overview(&overview_reply(copies_flows(agent, extra))["result"])
            .expect("the composite overview reads");
    let list = alfonso_core::wire::persona_flows::list_reply(
        &serde_json::to_vec(&list_reply(agent)).unwrap(),
    )
    .expect("the composite list reads");
    Shown::apply(&mut s.data.flows, |held| {
        held.lists.insert(Some(agent.to_owned()), Ok(overview));
        if let Some(read) = held.begin_persona(agent) {
            held.apply_persona(agent.to_owned(), read, Ok(list));
        }
        true
    });
}

fn view(s: &mut App) -> &mut Opened {
    opened(s)
}

/// Every section the copies give, Available's groups closed with their
/// active counts.
pub(super) fn copies(s: &mut App) {
    page(s);
}

/// Active closed, the Automatic group open with its kinds counted, and the
/// docs copy's disclosure open under Needs attention.
pub(super) fn opened_parts(s: &mut App) {
    page(s);
    let flows = &mut view(s).flows;
    flows.turn(section_part(Section::Active));
    flows.turn(group_part(Group::Automatic));
    flows.turn(copy_part(DOCS_COPY));
}

/// Active closed: its heading alone, over Available.
pub(super) fn collapsed(s: &mut App) {
    page(s);
    view(s).flows.turn(section_part(Section::Active));
}

/// The board copy's disclosure open after Prefrontal refused its Turn off,
/// on a page with a tool unchecked on Tools: the switch says the refusal,
/// and the link to the Flows place waits for the change to be saved or
/// cancelled.
pub(super) fn switch_refused(s: &mut App) {
    let agent = page(s);
    view(s).flows.turn(copy_part(BOARD_COPY));
    Shown::apply(&mut s.data.flows, |held| {
        held.persona_writes.insert(
            (agent.clone(), "board-tidy".into()),
            alfonso_core::wire::flows::PersonaWrite::Refused,
        );
        true
    });
    let tool = alfonso_core::panes::persona_config::Item::capability("aft:code.ast_grep/v1");
    if let Some(draft) = view(s).draft.as_mut() {
        draft.toggle(&tool, false);
    }
}
