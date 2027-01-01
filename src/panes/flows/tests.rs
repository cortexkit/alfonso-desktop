use alfonso_core::model::Source;
use std::{
    cell::{Cell, RefCell},
    time::{Duration, Instant},
};

use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::wire::{
    Link, Op,
    flows::{self, Overview, Page, PersonaWrite},
    persona_flows,
};
use rune::accesskit::Action;
use rune::{PhysicalInput, PhysicalKeyCode, Runtime};
use serde_json::{Value, json};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::*;
use crate::screen_tests::{click, recessed, rect_of, settle, top_of, window_of};
use crate::source::Data;
use crate::source::connection::testing::LinkControl;
use crate::source::screen_reader::Recorder;
use crate::state::WindowId;

mod key_waits;

const COPIES: &[u8] =
    include_bytes!("../../../fixtures/flows-phone-v1/overview-copies-and-removed.json");
const CATALOG: &[u8] = include_bytes!("../../../fixtures/flows-phone-v1/templates.json");

fn until(rt: &mut Runtime<App>, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(
            Instant::now() < deadline,
            "Flows window did not draw the expected state"
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn pinned_place(s: &mut App) {
    let mut value: Value = serde_json::from_slice(COPIES).unwrap();
    value["flows"][2]["last_run"] = json!({"outcome":"failed", "at_ms":1777593500000_i64});
    s.data.flows.apply_list(None, flows::overview(&value));
    s.data.flows.templates = Some(flows::templates(&serde_json::from_slice(CATALOG).unwrap()));
    s.model.source = Source::Live;
    s.show_view_keyed("Flows");
}

fn press_control(rt: &mut Runtime<App>, key: &str) {
    until(rt, |rt| rect_of(rt, key).is_some());
    click(rt, rect_of(rt, key).unwrap());
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn pane_id(rt: &Runtime<App>, component: Component) -> u64 {
    rt.state
        .view_of(crate::state::FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, kind)| *kind == component)
        .unwrap()
        .0
}

#[test]
fn flows_automation_ends_at_the_model_clock_without_a_new_reply() {
    let mut rt = window_of((1440., 900.));
    let end = super::scenes::END_TIME;
    let clock = Rc::new(Cell::new(end - 30_000));
    rt.update(|s, _| {
        super::scenes::ends_at(s, clock.get(), end);
        s.model.source = Source::Live;
        s.test_clock = Some(clock.clone());
    });
    crate::screen_tests::quiet_motion(&mut rt);
    until(&mut rt, |rt| top_of(rt, "Ends").is_some());
    clock.set(end + 30_000);
    rt.frame(61.);
    until(&mut rt, |rt| top_of(rt, "Ended").is_some());
    assert_eq!(rt.state.model.now, clock.get());
    assert!(top_of(&rt, "Ends").is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|s| s.starts_with("Ended ·")))
    );
}

#[test]
fn automation_selection_does_not_show_the_previous_automations_details_while_reading() {
    const NEXT: &str = "flow-phone-global";
    const OLD: &str = "Synthetic failure second line";
    const NEW: &str = "The selected automation’s recorded run";
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        crate::live_flows_readings(s);
        s.show_view_keyed("Flows");
    });
    until(&mut rt, |rt| top_of(rt, OLD).is_some());
    let list = pane_id(&rt, Component::Flows);
    let detail = crate::holder::pane_key(pane_id(&rt, Component::FlowDetails));
    let row = format!("flow-{list}{}", rules::flow_key(None, NEXT));
    let bounds = |rt: &Runtime<App>| [rect_of(rt, &row), rect_of(rt, &detail)];
    until(&mut rt, |rt| bounds(rt).iter().all(Option::is_some));
    let before = bounds(&rt);
    press_control(&mut rt, &row);
    until(&mut rt, |rt| {
        rt.state.data.flows.picked.as_deref() == Some(NEXT)
    });
    rt.update(|s, _| assert!(s.data.flows.begin_details(NEXT)));
    for _ in 0..66 {
        rt.frame(1. / 60.);
        assert!(top_of(&rt, OLD).is_none());
        assert!(top_of(&rt, NEW).is_none());
    }
    assert_eq!(bounds(&rt), before);
    let mut answer: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/flows-phone-v1/details.json"
    ))
    .unwrap();
    answer["flow_id"] = json!(NEXT);
    answer["manifest"]["id"] = json!(NEXT);
    answer["owner"] = Value::Null;
    answer["audience"] = json!({"kind":"global"});
    answer["runs"][0]["error"] = json!(NEW);
    rt.update(|s, _| {
        s.data
            .flows
            .apply_details(NEXT.into(), flows::details(&answer))
    });
    until(&mut rt, |rt| top_of(rt, NEW).is_some());
    assert!(top_of(&rt, OLD).is_none());
}

#[test]
fn flows_show_the_pinned_overview_and_shared_details() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        crate::live_flows_readings(s);
        s.show_view_keyed("Flows");
    });
    settle(&mut rt, 3);
    let shown = |words| top_of(&rt, words).unwrap_or_else(|| panic!("missing {words}"));
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some("Synthetic flow"))
            .count(),
        5
    );
    assert!(shown("WHAT IT DOES") < shown("State"));
    assert!(shown("State") < shown("IT MAY CALL"));
    assert!(shown("Mock: 2 operations") < shown("OUTPUT GOES TO"));
    // The output goes to a Fonso this fleet doesn't list.
    assert!(shown("OUTPUT GOES TO") < shown("RECENT RUNS"));
    assert!(top_of(&rt, "A Fonso").is_some());
    assert!(shown("Synthetic failure second line") < shown("INSTALLS"));
    assert!(shown("INSTALLS") < shown("Uninstall"));
    assert!(shown("Uninstall") < shown("It stops running on this computer. Its history stays."));
    assert!(recessed(&rt, pane_id(&rt, Component::Flows)));
    let detail = pane_id(&rt, Component::FlowDetails);
    let button_key = format!("flow-{detail}-uninstall");
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&button_key)
                && e.role == "button"
                && e.label.as_deref() == Some("Uninstall"))
    );
}

/// Where `words` are drawn in the list of flows.
fn in_list(rt: &Runtime<App>, words: &str) -> [f32; 4] {
    let list = rect_of(rt, &list_key(pane_id(rt, Component::Flows))).unwrap();
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
        .map(|e| e.rect)
        .find(|rect| rect[0] >= list[0] && rect[0] < list[0] + list[2])
        .unwrap_or_else(|| panic!("{words:?} in the list"))
}

/// Titles, and the lines under them, start at one edge in every row: a
/// group's, one of its flows' and that of a flow that stands alone.
#[test]
fn every_rows_words_start_at_one_edge() {
    for size in [(1440., 1100.), (1000., 1100.)] {
        let rt = crate::screen_tests::buttons::scene("flows-story-persona", size);
        let group = in_list(&rt, "Tidy this Fonso\u{2019}s board");
        for words in [
            "Tidy Mae\u{2019}s board",
            "Every 6 hours, looks for old work and missed dates on Mae\u{2019}s board.",
            "Reminders",
            "Each wakes one Fonso once, at a time it chose.",
            "word-checks-watch",
        ] {
            let at = in_list(&rt, words);
            assert!(
                (at[0] - group[0]).abs() <= 0.5,
                "{words:?} at {at:?}, the group at {group:?}: {size:?}"
            );
        }
        // The count stands on the title's line.
        let count = in_list(&rt, "2 Fonsos");
        let middle = |rect: [f32; 4]| rect[1] + rect[3] / 2.;
        assert!(
            (middle(count) - middle(group)).abs() <= 1.,
            "{count:?} {group:?}"
        );
    }
}

/// A list without groups has no arrows, so its rows leave no room for one.
#[test]
fn rows_of_a_list_without_groups_start_with_their_mark() {
    let inset = |scene: &str, words: &str| {
        let rt = crate::screen_tests::buttons::scene(scene, (1440., 900.));
        let list = rect_of(&rt, &list_key(pane_id(&rt, Component::Flows))).unwrap();
        in_list(&rt, words)[0] - list[0]
    };
    let alone = inset("flows-live", "Synthetic flow");
    let beside = inset("flows-story-persona", "word-checks-watch");
    assert!((beside - alone - 20.).abs() <= 0.5, "{beside} {alone}");
}

/// Nobody reads an id: a Fonso the fleet doesn't list is one without a name,
/// and a flow's own id doesn't stand beside its title.
#[test]
fn no_id_stands_on_the_page() {
    for scene in ["flows-live", "flows-managed", "flows-story-persona"] {
        let rt = crate::screen_tests::buttons::scene(scene, (1440., 900.));
        for element in rt.elements() {
            let words = [element.text, element.label];
            for words in words.iter().flatten() {
                assert!(
                    !words.contains("agent_") && !words.contains("Agent_"),
                    "{words:?} in {scene}"
                );
                assert!(!words.contains("workspace workspace"), "{words:?}");
            }
        }
        let details = pane_id(&rt, Component::FlowDetails);
        let pane = rect_of(&rt, &crate::holder::pane_key(details)).unwrap();
        assert!(!rt.elements().iter().any(|e| {
            e.rect[0] >= pane[0]
                && e.text
                    .as_deref()
                    .is_some_and(|text| text.starts_with("board-tidy_"))
        }));
    }
}

#[test]
fn flows_expand_a_group_and_switch_between_templates_and_its_flows() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| pinned_place(s));
    let pane = pane_id(&rt, Component::Flows);
    let details = pane_id(&rt, Component::FlowDetails);
    until(&mut rt, |rt| top_of(rt, "phone-template").is_some());
    assert!(top_of(&rt, "Quick for Owner").is_none());
    press_control(&mut rt, &format!("flows-{pane}-group-phone-template"));
    until(&mut rt, |rt| top_of(rt, "Quick for Owner").is_some());
    press_control(
        &mut rt,
        &format!("flow-{pane}-phone-template_1232fc72ba51bed7"),
    );
    until(&mut rt, |rt| {
        let title = |e: &rune::ElementInfo| e.text.as_deref() == Some("Quick for Owner");
        rt.elements().iter().filter(|e| title(e)).count() == 2
    });

    press_control(&mut rt, &format!("flows-{pane}-tab-Templates"));
    press_control(&mut rt, &format!("flow-template-{pane}-phone-template"));
    until(&mut rt, |rt| {
        top_of(rt, "Tone, Limit, When").is_some() && top_of(rt, "MADE FROM IT · 2").is_some()
    });
    assert!(top_of(&rt, "Who may make one").is_some());
    press_control(&mut rt, &format!("flow-template-{details}-show"));
    until(&mut rt, |rt| top_of(rt, "2 of 2 match").is_some());
    assert_eq!(rt.state.data.flows.tab, Tab::Flows);
    assert_eq!(
        selection(&rt.state, crate::state::FIRST).query,
        "phone-template"
    );
}

#[test]
fn flows_persona_title_shows_in_templates_and_the_heading_keeps_the_package() {
    const OVERVIEW: &[u8] =
        include_bytes!("../../../fixtures/flows-phone-v1/overview-persona-title.json");
    const CATALOG: &[u8] =
        include_bytes!("../../../fixtures/flows-phone-v1/templates-persona-title.json");
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        let overview: Value = serde_json::from_slice(OVERVIEW).unwrap();
        s.data.flows.apply_list(None, flows::overview(&overview));
        let catalog: Value = serde_json::from_slice(CATALOG).unwrap();
        s.data.flows.templates = Some(flows::templates(&catalog));
        s.model.source = Source::Live;
        s.show_view_keyed("Flows");
    });
    // The heading says what the flows do. Basal's persona on a flow names
    // the persona that approves it, not what keeps it in place: in this
    // sample a module keeps the copy, so the group's chip names the module,
    // by words made from its id while the catalog names no modules.
    until(&mut rt, |rt| top_of(rt, "phone-persona").is_some());
    assert!(top_of(&rt, "Context and Memory Manager").is_some());
    assert!(top_of(&rt, "Docs Helper").is_none());
    let pane = pane_id(&rt, Component::Flows);
    press_control(&mut rt, &format!("flows-{pane}-tab-Templates"));
    press_control(&mut rt, &format!("flow-template-{pane}-phone-persona"));
    until(&mut rt, |rt| top_of(rt, "MADE FROM IT · 1").is_some());
    // A template's details name the same title where the persona id was.
    assert!(top_of(&rt, "Every Fonso with the Docs Helper persona").is_some());
}

/// Picks the one flow of a pinned overview, read in full from its own row.
fn pick_pinned(s: &mut App, bytes: &[u8]) {
    let overview: Value = serde_json::from_slice(bytes).unwrap();
    let row = &overview["flows"][0];
    let id = row["flow_id"].as_str().unwrap().to_owned();
    s.data.flows.apply_list(None, flows::overview(&overview));
    s.data.flows.apply_details(id.clone(), flows::details(row));
    rules::pick(&mut s.data.flows, id);
}

#[test]
fn flows_a_copy_a_module_keeps_says_why_where_uninstall_would_be() {
    const KEPT: &str = "Context and Memory Manager keeps this automation in place, so it can’t be uninstalled here.";
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        pinned_place(s);
        pick_pinned(
            s,
            include_bytes!("../../../fixtures/flows-phone-v1/overview-managed-by-module.json"),
        );
    });
    until(&mut rt, |rt| top_of(rt, KEPT).is_some());
    assert!(top_of(&rt, "Uninstall").is_none());
    // An Alfonso's own copy names the persona that approves its version,
    // and nothing keeps it: it may be uninstalled.
    rt.update(|s, _| {
        pick_pinned(
            s,
            include_bytes!("../../../fixtures/flows-phone-v1/overview-own-remind-at.json"),
        )
    });
    until(&mut rt, |rt| top_of(rt, "Uninstall").is_some());
    assert!(top_of(&rt, KEPT).is_none());
}

#[test]
fn flows_search_state_and_alfonso_filters_use_the_new_controls() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| pinned_place(s));
    let pane = pane_id(&rt, Component::Flows);
    let agent = rt.state.model.agents[0].id.clone();
    press_control(&mut rt, &controls::search_key(pane));
    press(&mut rt, Key::Text("00:30:00".into()));
    until(&mut rt, |rt| top_of(rt, "1 of 2 match").is_some());
    assert!(top_of(&rt, "Quick for Owner").is_none());
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Quick for Owner at "))
    }));
    press(&mut rt, Key::Escape);
    press_control(&mut rt, &format!("flows-{pane}-filter-Failed"));
    until(&mut rt, |rt| top_of(rt, "1 of 2 failed").is_some());
    assert!(top_of(&rt, "1 failed").is_some());
    press_control(&mut rt, &controls::scope_key(pane));
    until(&mut rt, |rt| holds(rt, crate::ui::picker::FIELD));
    let name = rt.state.model.agents[0].name.clone();
    press(&mut rt, Key::Text(name.clone()));
    until(&mut rt, |rt| picker_option(rt, &name).is_some());
    let row = picker_option(&rt, &name).unwrap();
    press_control(&mut rt, &row);
    until(&mut rt, |rt| {
        chosen_scope(&rt.state).as_ref() == Some(&agent) && top_of(rt, "1 of 2 failed").is_some()
    });
}

fn pinned_reply(bytes: &[u8]) -> Vec<u8> {
    let vector: Value = serde_json::from_slice(bytes).unwrap();
    serde_json::to_vec(&vector["reply"]).unwrap()
}

const SAGE: &str = "agent_sample_sage";
const CALENDAR: &str = "sample-calendar_61666885b4a4d111";
const PERSONA_LIST: &[u8] = include_bytes!("../../../fixtures/persona-flows-v1/list.json");

/// Basal's row for Sage's persona flow, the calendar, with `edit` applied,
/// landed as the only installed flow, as a list read lands.
fn land_calendar(data: &mut Data, edit: impl FnOnce(&mut Value)) {
    let mut flow = json!({"flow_id":CALENDAR,"title":"Calendar","purpose":"A persona’s flow.","state":"enabled","owner":SAGE,
        "persona":{"id":"sample-sage","package":"sample-calendar","off":false,"source_kind":"package"},
        "managed_by":{"kind":"persona","persona_id":"sample-sage","title":"Sage"}});
    edit(&mut flow);
    let value = json!({"flows": [flow], "removed_count": 0});
    data.flows.apply_list(None, flows::overview(&value));
}

/// Prefrontal's pinned list of Sage's persona flows, with `edit` applied to
/// its row for the calendar, landed as a list read lands.
fn land_persona_list(data: &mut Data, edit: impl FnOnce(&mut Value)) {
    let mut reply: Value = serde_json::from_slice(&pinned_reply(PERSONA_LIST)).unwrap();
    let rows = reply["result"]["flows"].as_array_mut().unwrap();
    edit(
        rows.iter_mut()
            .find(|row| row["package"] == "sample-calendar")
            .unwrap(),
    );
    let list = persona_flows::list_reply(&serde_json::to_vec(&reply).unwrap());
    data.flows.personas.insert(SAGE.into(), list);
}

/// The pinned template catalog with a template for the calendar's package
/// titled `title`, landed as a catalog read lands. A persona flow's details
/// show its package's template title, not the flow's own.
fn land_template(data: &mut Data, title: Option<&str>) {
    let mut catalog: Value = serde_json::from_slice(CATALOG).unwrap();
    catalog["templates"].as_array_mut().unwrap().push(json!({
        "copies": 1,
        "made_by": {"personas": ["sample-sage"]},
        "name": "sample-calendar",
        "params": [],
        "purpose": "A persona’s flow.",
        "requires": {"modules": []},
        "title": title,
        "version": 1,
    }));
    data.flows.templates = Some(flows::templates(&catalog));
}

/// Prefrontal's side of the persona switch: every request the window sent,
/// in order, each answered from the pinned samples, and whether the last
/// change turned the calendar off.
#[derive(Clone, Default)]
struct Prefrontal {
    sent: Rc<RefCell<Vec<(Op, Value)>>>,
    off: Rc<Cell<bool>>,
}

impl Prefrontal {
    fn sent(&self) -> Vec<(Op, Value)> {
        self.sent.borrow().clone()
    }

    /// Has `s` send its persona flow writes and rereads here.
    fn answer_for(&self, s: &mut App) {
        let (recorded, viewed) = (self.sent.clone(), self.off.clone());
        s.place_write_calls = Some(Box::new(move |op, params| {
            recorded.borrow_mut().push((op, params.clone()));
            let reply = match op {
                Op::CorePersonaFlowsOverride if params["disabled"] == true => {
                    viewed.set(true);
                    include_bytes!("../../../fixtures/persona-flows-v1/override-disable.json")
                        .as_slice()
                }
                Op::CorePersonaFlowsOverride if params["clear"] == true => {
                    viewed.set(false);
                    include_bytes!("../../../fixtures/persona-flows-v1/override-clear.json")
                        .as_slice()
                }
                Op::CorePersonaFlowsList if viewed.get() => {
                    include_bytes!("../../../fixtures/persona-flows-v1/list-after-disable.json")
                }
                Op::CorePersonaFlowsList => {
                    include_bytes!("../../../fixtures/persona-flows-v1/list-after-clear.json")
                }
                _ => panic!("unexpected call {op:?} {params}"),
            };
            Some(Ok(pinned_reply(reply)))
        }));
    }
}

/// The requests one press on the calendar's switch sends: the change, then
/// the list read again.
fn turned(off: bool) -> Vec<(Op, Value)> {
    let change = if off {
        json!({"agent":SAGE,"package":"sample-calendar","disabled":true})
    } else {
        json!({"agent":SAGE,"package":"sample-calendar","clear":true})
    };
    vec![
        (Op::CorePersonaFlowsOverride, change),
        (Op::CorePersonaFlowsList, json!({"agent":SAGE})),
    ]
}

/// What the gate passes for turning the calendar off, or on.
fn switch_operation(off: bool) -> Operation {
    Operation::persona_flow(SAGE, "sample-calendar", !off)
}

/// A Flows window whose details show Sage's calendar, a persona flow
/// Prefrontal lets the person turn off for Sage, titled “Calendar” by its
/// package's template, with `edit` applied to Basal's row for it. Its gate
/// has settled and its writes go to `prefrontal`.
fn persona_window(prefrontal: &Prefrontal, edit: impl FnOnce(&mut Value)) -> Runtime<App> {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| {
        pinned_place(s);
        land_template(&mut s.data, Some("Calendar"));
        land_calendar(&mut s.data, edit);
        s.model.agents[0].id = SAGE.into();
        s.model.agents[0].name = "Sage".into();
        land_persona_list(&mut s.data, |_| {});
        rules::pick(&mut s.data.flows, CALENDAR.into());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        prefrontal.answer_for(s);
    });
    until(&mut rt, |rt| rect_of(rt, &switch_key(rt)).is_some());
    rt
}

fn switch_key(rt: &Runtime<App>) -> String {
    format!(
        "flow-{}-persona-switch",
        pane_id(rt, Component::FlowDetails)
    )
}

/// Has the window's computer checks go to a recorded connection, linked
/// and on epoch 8, and forgets what the gate saw until then.
fn record_checks(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    settle(rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
}

/// [`persona_window`] with its computer checks recorded ([`record_checks`]).
fn checked_persona_window(prefrontal: &Prefrontal, edit: impl FnOnce(&mut Value)) -> Runtime<App> {
    let mut rt = persona_window(prefrontal, edit);
    record_checks(&mut rt);
    rt
}

fn recorder(rt: &mut Runtime<App>) -> &mut Recorder {
    rt.state.screen_reader.recorded.as_mut().unwrap()
}

/// Each check's words and whether it let the answer stand for later
/// actions, as the connection was given them.
fn summaries(rt: &mut Runtime<App>) -> Vec<(String, bool)> {
    recorder(rt)
        .asks
        .iter()
        .map(|asked| (asked.summary.clone(), asked.reuse))
        .collect()
}

fn spoken(rt: &mut Runtime<App>) -> Vec<(WindowId, &'static str)> {
    recorder(rt).spoken.clone()
}

/// The kind of each press that passed the gate for a write since the last
/// call.
fn admitted(rt: &mut Runtime<App>) -> Vec<Press> {
    std::mem::take(&mut recorder(rt).admitted)
}

/// Answers check `at` now, by the gate's clock. Whether the window still
/// waited for that answer.
fn answer(rt: &mut Runtime<App>, at: usize, outcome: Outcome) -> bool {
    let now = crate::gate::now(&rt.state);
    recorder(rt).asks[at].answer(outcome, now)
}

fn confirmed() -> Outcome {
    Outcome::Confirmed { window_ms: 0 }
}

/// A screen reader's press on the persona switch, and the frame after it.
fn assistive_switch(rt: &mut Runtime<App>) {
    let key = switch_key(rt);
    assert!(rt.accessibility_action(&key, Action::Click, None));
    rt.frame(0.);
}

/// The details pane takes the keyboard, a second after the last press.
fn keys_to_details(rt: &mut Runtime<App>) {
    let details = pane_id(rt, Component::FlowDetails);
    rt.update(|s, tx| {
        tx.focus(crate::holder::pane_key(details), false);
        s.gate_clock += 1.;
    });
}

/// The T key with the physical key behind it, down and then up.
fn physical_t(rt: &mut Runtime<App>) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::KeyT,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent {
                key: Key::Text("t".into()),
                mods: Mods::default(),
            },
            Some('t'),
        );
        rt.frame(0.);
    }
}

// A click is the person's own press and turns the flow off at once. The T
// key with no physical key behind it asks the computer check first, sends
// nothing until the check is confirmed, and then sends exactly the change
// the switch showed.
#[test]
fn flows_persona_turn_off_and_on_send_one_request_per_press() {
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    let key = switch_key(&rt);
    until(&mut rt, |rt| top_of(rt, "Turn off for Sage").is_some());
    assert!(top_of(&rt, "Uninstall").is_none());
    press_control(&mut rt, &key);
    assert_eq!(
        prefrontal.sent(),
        turned(true),
        "one admitted Turn off press must send exactly one disable request followed by a list reread"
    );
    assert_eq!(crate::gate::take_attempted(), [switch_operation(true)]);
    assert_eq!(crate::gate::take_authorized(), [switch_operation(true)]);
    assert_eq!(admitted(&mut rt), [Press::Direct]);
    assert_eq!(summaries(&mut rt), [], "the click asked a computer check");
    until(&mut rt, |rt| top_of(rt, "Turn on for Sage").is_some());
    keys_to_details(&mut rt);
    press(&mut rt, Key::Text("t".into()));
    assert_eq!(
        summaries(&mut rt),
        [("Turn the automation Calendar on".to_owned(), false)]
    );
    assert_eq!(prefrontal.sent(), turned(true), "sent before the check");
    assert_eq!(crate::gate::take_attempted(), []);
    assert_eq!(crate::gate::take_authorized(), []);
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(&prefrontal.sent()[2..], turned(false));
    assert_eq!(crate::gate::take_authorized(), [switch_operation(false)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    until(&mut rt, |rt| top_of(rt, "Turn off for Sage").is_some());
    settle(&mut rt, 6);
    assert_eq!(prefrontal.sent().len(), 4, "sent again");
    assert_eq!(spoken(&mut rt), []);
}

#[test]
fn flows_show_removed_only_on_request_and_scroll_for_the_next_page() {
    use crate::source::flow_reads::Demand;
    let mut rt = window_of((1100., 620.));
    rt.update(|s, _| pinned_place(s));
    let pane = pane_id(&rt, Component::Flows);
    assert!(
        Demand::visible(&rt.state, crate::state::FIRST)
            .begin_removed(&mut rt.state.data.flows)
            .is_none()
    );
    press_control(&mut rt, &format!("flows-{pane}-removed"));
    let (scope, page) = Demand::visible(&rt.state, crate::state::FIRST)
        .begin_removed(&mut rt.state.data.flows)
        .expect("Show requests the first page");
    assert_eq!(page, Page::First);
    let first = json!({"removed_count":21, "removed_next_cursor":"opaque-next", "flows": (0..20).map(|i| json!({
        "flow_id":format!("removed-{i}"),"title":format!("Removed flow {i}"),"state":"removed","purpose":"A removed flow’s history."
    })).collect::<Vec<_>>()});
    rt.update(|s, _| {
        s.data
            .flows
            .removed
            .get_mut(&scope)
            .unwrap()
            .apply(page, flows::overview(&first))
    });
    until(&mut rt, |rt| top_of(rt, "Removed flow 0").is_some());
    assert!(
        Demand::visible(&rt.state, crate::state::FIRST)
            .begin_removed(&mut rt.state.data.flows)
            .is_none()
    );
    rt.update(|_, tx| tx.scroll_to_y(list_key(pane), 10000.));
    until(&mut rt, |rt| {
        removed_near(&rt.state, crate::state::FIRST, &None)
    });
    let (scope, next) = Demand::visible(&rt.state, crate::state::FIRST)
        .begin_removed(&mut rt.state.data.flows)
        .expect("the end requests the next page");
    assert_eq!(next, Page::More("opaque-next".into()));
    let last = json!({"removed_count":21,"removed_next_cursor":null,"flows":[{"flow_id":"last","title":"Oldest flow","state":"removed"}]});
    rt.update(|s, tx| {
        s.data
            .flows
            .removed
            .get_mut(&scope)
            .unwrap()
            .apply(next, flows::overview(&last));
        tx.scroll_to_y(list_key(pane), 10000.);
    });
    until(&mut rt, |rt| top_of(rt, "Oldest flow").is_some());
    assert!(
        Demand::visible(&rt.state, crate::state::FIRST)
            .begin_removed(&mut rt.state.data.flows)
            .is_none()
    );
}

#[test]
fn flows_show_undo_skip_reasons_in_history_and_details() {
    use crate::source::flow_reads::Demand;
    for (sample, words) in [
        (
            include_str!("../../../fixtures/flows-causes-v1-pretag4/phone-undo-reminder.json"),
            "This reminder came due while a restored copy of the data was in use. It may already have been sent, so it wasn’t sent again.",
        ),
        (
            include_str!("../../../fixtures/flows-causes-v1-pretag4/phone-undo-automation.json"),
            "This automation came due while a restored copy of the data was in use. It may already have run, so it wasn’t run again.",
        ),
    ] {
        let reply: Value = serde_json::from_str(sample).unwrap();
        let id = reply["details"]["flow_id"].as_str().unwrap();
        let mut rt = window_of((1440., 1100.));
        rt.update(|s, _| {
            pinned_place(s);
            s.data.flows.apply_list(
                None,
                flows::overview(&json!({"removed_count":1,"flows":[]})),
            );
        });
        let pane = pane_id(&rt, Component::Flows);
        press_control(&mut rt, &format!("flows-{pane}-removed"));
        let (scope, page) = Demand::visible(&rt.state, crate::state::FIRST)
            .begin_removed(&mut rt.state.data.flows)
            .expect("Show requests the history");
        let overview = serde_json::to_vec(&json!({"result": reply["overview"]})).unwrap();
        rt.update(|s, _| {
            s.data
                .flows
                .removed
                .get_mut(&scope)
                .unwrap()
                .apply(page, flows::overview_reply(&overview));
        });
        let count = |rt: &Runtime<App>| {
            rt.elements()
                .iter()
                .filter(|e| !e.exiting && e.text.as_deref() == Some(words))
                .count()
        };
        until(&mut rt, |rt| count(rt) == 1);
        in_list(&rt, words);
        press_control(
            &mut rt,
            &format!("flow-{pane}{}", rules::flow_key(None, id)),
        );
        until(&mut rt, |rt| count(rt) == 2);
        rt.update(|s, _| {
            s.data
                .flows
                .apply_details(id.to_owned(), flows::details(&reply["details"]))
        });
        until(&mut rt, |rt| {
            top_of(rt, "Exercises the history of a one-time template instance.").is_some()
        });
        assert_eq!(count(&rt), 2);
    }
}

#[test]
fn flow_panes_show_unread_failure_and_answered_empty_separately() {
    const FAILED: &str = "Automations doesn’t share flows with this app yet.";
    let mut rt = window_of((900., 700.));
    for component in [Component::Flows, Component::FlowDetails] {
        rt.update(move |s, _| {
            s.model.source = Source::Live;
            // The Flows place's list stands in no Alfonso's group: a Flows
            // pane in a group waits for its own Alfonso's read instead.
            if component == Component::Flows {
                crate::pane_outside(s, component);
            } else {
                crate::pane_alone(s, component);
            }
            s.data.flows.lists.clear();
        });
        settle(&mut rt, 2);
        assert!(top_of(&rt, "Reading…").is_some());
        assert_eq!(
            recessed(&rt, pane_id(&rt, component)),
            component == Component::Flows
        );
        rt.update(|s, _| s.data.flows.apply_list(None, Err(FAILED.into())));
        settle(&mut rt, 2);
        assert!(top_of(&rt, FAILED).is_some());
        assert_eq!(
            recessed(&rt, pane_id(&rt, component)),
            component == Component::Flows
        );
        rt.update(|s, _| {
            s.data.flows.apply_list(
                None,
                Ok((
                    Overview {
                        as_of: 0,
                        flows: vec![],
                        membership_unknown: false,
                        ..Overview::default()
                    },
                    vec![],
                )),
            )
        });
        settle(&mut rt, 2);
        let words = if component == Component::Flows {
            "No automations installed"
        } else {
            "Pick an automation to see it in full."
        };
        assert!(top_of(&rt, words).is_some());
    }
    rt.update(|s, _| {
        crate::live_flows_readings(s);
        s.data.flows.details.clear();
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Reading…").is_some());
    rt.update(|s, _| {
        s.data
            .flows
            .apply_details("flow-phone-owned".into(), Err(FAILED.into()))
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, FAILED).is_some());
    assert!(top_of(&rt, "Synthetic flow").is_some());
}

#[test]
fn paired_automations_damaged_read_names_its_computer_without_the_local_doctor() {
    use crate::source::flow_reads::scene_there;
    use alfonso_core::wire::{
        DamagedRead, SnapshotEvent,
        flows::{OverviewFailure, There},
    };

    let mut rt = window_of((1000., 700.));
    rt.update(|s, _| {
        crate::pane_outside(s, Component::Flows);
        let now = s.model.now;
        scene_there(
            &mut s.data,
            "Mini",
            ("bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", "Studio"),
            true,
            |link| {
                let mut there = There::new(1);
                there.over_link(Some(link), now);
                let damage = DamagedRead::from_refusal(
                    "basal",
                    "store_damaged",
                    "The automations can't be read.",
                )
                .unwrap()
                .on_other_computer(Some("Studio"));
                there.take(
                    &None,
                    SnapshotEvent::Read(Err(OverviewFailure::Damaged(damage))),
                    None,
                    now,
                );
                there
            },
        );
    });
    settle(&mut rt, 4);
    assert!(top_of(&rt, "On Studio: The automations can't be read.").is_some());
    assert!(
        rect_of(
            &rt,
            &crate::panes::damaged_doctor_key(pane_id(&rt, Component::Flows))
        )
        .is_none()
    );
}

#[test]
fn flow_details_keys_scroll_its_drawn_body() {
    let mut rt = window_of((520., 260.));
    rt.update(|s, _| {
        crate::live_flows_readings(s);
        crate::pane_alone(s, Component::FlowDetails);
    });
    let pane = pane_id(&rt, Component::FlowDetails);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 3);
    let y = |rt: &Runtime<App>| top_of(rt, "State").expect("the facts are drawn");
    let before = y(&rt);
    press(&mut rt, Key::Down);
    assert_eq!(y(&rt), before - 48.);
    press(&mut rt, Key::End);
    assert!(y(&rt) < before - 48.);
    press(&mut rt, Key::Home);
    assert_eq!(y(&rt), before);
}

#[test]
fn flow_details_say_how_to_fill_them_until_a_flow_or_template_is_picked() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| pinned_place(s));
    let pane = pane_id(&rt, Component::Flows);
    until(&mut rt, |rt| {
        top_of(rt, "phone-template").is_some()
            && top_of(rt, "Pick an automation to see it in full.").is_some()
    });
    press_control(&mut rt, &format!("flows-{pane}-tab-Templates"));
    until(&mut rt, |rt| {
        top_of(rt, "Pick a template to see it in full.").is_some()
    });
    press_control(&mut rt, &format!("flow-template-{pane}-phone-template"));
    until(&mut rt, |rt| top_of(rt, "MADE FROM IT · 2").is_some());
    assert!(top_of(&rt, "Pick a template to see it in full.").is_none());
}

#[test]
fn flows_a_group_without_an_icon_shows_the_workflow_mark_as_large_as_a_sent_one() {
    let mut rt = window_of((1400., 820.));
    rt.update(|s, _| pinned_place(s));
    let pane = pane_id(&rt, Component::Flows);
    let size = |rt: &Runtime<App>, key: &str| rect_of(rt, key).map(|[_, _, w, h]| [w, h]);
    let sent = format!("flows-{pane}-group-phone-template-icon-bell");
    until(&mut rt, |rt| size(rt, &sent).is_some());
    // The catalog names no icon for this package; its slot holds Lucide's
    // workflow mark, the size of the bell Basal named for the other.
    assert_eq!(
        size(
            &rt,
            &format!("flows-{pane}-group-phone-persona-icon-workflow")
        ),
        size(&rt, &sent)
    );
    assert_eq!(size(&rt, &sent), Some([16., 16.]));
}

const BY_AGENT: &[u8] = include_bytes!("../../../fixtures/flows-phone-v1/overview-by-agent.json");

/// The Flows place at rest, with Mae's own list read too, so a pick of Mae
/// shows its flows at once. Gives the Alfonso picker's button.
fn picker_place(rt: &mut Runtime<App>) -> String {
    rt.update(|s, _| {
        pinned_place(s);
        let by_agent: Value = serde_json::from_slice(BY_AGENT).unwrap();
        s.data
            .flows
            .apply_list(Some("Mae".into()), flows::overview(&by_agent));
    });
    until(rt, |rt| top_of(rt, "phone-template").is_some());
    controls::scope_key(pane_id(rt, Component::Flows))
}

fn picker_open(rt: &Runtime<App>) -> bool {
    rt.state.windows.first().picker.is_open()
}

/// The rows the open picker shows, top to bottom, by the names a screen
/// reader reads.
fn picker_rows(rt: &Runtime<App>) -> Vec<String> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| {
            e.role == "option"
                && !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("picker-row-"))
        })
        .map(|e| (e.rect[1], e.label.unwrap_or_default()))
        .collect();
    rows.sort_by(|a, b| a.0.total_cmp(&b.0));
    rows.into_iter().map(|(_, name)| name).collect()
}

/// The key of the picker's row named `name`, while it is drawn. The rail
/// lists the same names as options, so only the picker's rows count.
fn picker_option(rt: &Runtime<App>, name: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .filter(|e| e.role == "option" && !e.exiting && e.label.as_deref() == Some(name))
        .filter_map(|e| e.key)
        .find(|key| key.starts_with("picker-row-"))
}

/// The element holding the keyboard, by its key, and whether it shows its
/// ring.
fn holder(rt: &Runtime<App>) -> Option<(String, bool)> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .map(|e| (e.key.unwrap_or_default(), e.focus_visible))
}

fn holds(rt: &Runtime<App>, key: &str) -> bool {
    holder(rt).is_some_and(|(at, _)| at == key)
}

/// Draws frames until `ready`, or fails naming `what` with where the
/// keyboard is and what the picker shows.
fn picker_until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    while !ready(rt) {
        assert!(
            Instant::now() < deadline,
            "{what} never happened: keyboard on {:?}, picker open {}, rows {:?}, scope {:?}",
            holder(rt),
            picker_open(rt),
            picker_rows(rt),
            rt.state.data.flows.scope,
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn flows_alfonso_picker_opens_from_a_click_without_rings_and_typing_then_keys_pick() {
    let mut rt = window_of((1400., 820.));
    let button = picker_place(&mut rt);
    press_control(&mut rt, &button);
    picker_until(&mut rt, "the search field took the keyboard", |rt| {
        holds(rt, crate::ui::picker::FIELD)
    });
    assert!(
        rt.elements().iter().all(|e| !e.focus_visible),
        "a click that opened the picker drew a ring"
    );
    assert_eq!(
        picker_rows(&rt).first().map(String::as_str),
        Some("Every Fonso")
    );
    press(&mut rt, Key::Text("mae".into()));
    picker_until(&mut rt, "typing mae left only Mae", |rt| {
        picker_rows(rt) == ["Mae"]
    });
    assert!(
        holds(&rt, crate::ui::picker::FIELD),
        "typing kept the search field"
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Enter);
    picker_until(&mut rt, "Return read Mae's flows", |rt| {
        rt.state.data.flows.scope.as_deref() == Some("Mae")
            && top_of(rt, "phone-template").is_none()
            && top_of(rt, "Synthetic flow").is_some()
    });
    assert!(!picker_open(&rt), "Return closed the picker");
    picker_until(&mut rt, "the button took the keyboard back", |rt| {
        holds(rt, &button)
    });
}

#[test]
fn flows_alfonso_picker_escape_clears_the_words_then_closes_and_returns_the_keyboard() {
    let mut rt = window_of((1400., 820.));
    let button = picker_place(&mut rt);
    press_control(&mut rt, &button);
    picker_until(&mut rt, "the search field took the keyboard", |rt| {
        holds(rt, crate::ui::picker::FIELD)
    });
    press(&mut rt, Key::Text("xyz".into()));
    picker_until(&mut rt, "the list said nothing matches", |rt| {
        top_of(rt, "No Fonso matches").is_some()
    });
    assert!(picker_rows(&rt).is_empty());
    press(&mut rt, Key::Escape);
    picker_until(&mut rt, "the first Escape brought every row back", |rt| {
        picker_rows(rt).first().map(String::as_str) == Some("Every Fonso")
    });
    assert!(picker_open(&rt), "the first Escape only cleared the words");
    assert!(top_of(&rt, "No Fonso matches").is_none());
    press(&mut rt, Key::Escape);
    picker_until(&mut rt, "the second Escape closed the picker", |rt| {
        !picker_open(rt) && rect_of(rt, crate::ui::picker::PANEL).is_none()
    });
    picker_until(&mut rt, "the button took the keyboard back", |rt| {
        holds(rt, &button)
    });
    assert_eq!(rt.state.data.flows.scope, None, "Escape picked nothing");
}

#[test]
fn flows_alfonso_picker_closes_at_a_click_outside_and_a_clicked_row_picks_without_rings() {
    let mut rt = window_of((1400., 820.));
    let button = picker_place(&mut rt);
    press_control(&mut rt, &button);
    picker_until(&mut rt, "the picker opened", |rt| {
        rect_of(rt, crate::ui::picker::PANEL).is_some()
    });
    let [x, _, w, _] = rect_of(&rt, crate::ui::picker::PANEL).unwrap();
    assert!(x + w < 1280., "the panel hangs under the list's button");
    // Over the flow details, well clear of the panel.
    click(&mut rt, [1280., 700., 20., 20.]);
    picker_until(&mut rt, "a click outside closed the picker", |rt| {
        !picker_open(rt)
    });
    assert_eq!(
        rt.state.data.flows.scope, None,
        "a click outside picked nothing"
    );
    picker_until(&mut rt, "the button took the keyboard back", |rt| {
        holds(rt, &button)
    });
    assert!(
        !holder(&rt).unwrap().1,
        "a click outside drew a ring on the button"
    );

    press_control(&mut rt, &button);
    picker_until(&mut rt, "the search field took the keyboard", |rt| {
        holds(rt, crate::ui::picker::FIELD)
    });
    press(&mut rt, Key::Text("mae".into()));
    picker_until(&mut rt, "typing mae showed Mae's row", |rt| {
        picker_option(rt, "Mae").is_some()
    });
    let row = picker_option(&rt, "Mae").unwrap();
    press_control(&mut rt, &row);
    picker_until(&mut rt, "a click on Mae's row picked it", |rt| {
        rt.state.data.flows.scope.as_deref() == Some("Mae") && holds(rt, &button)
    });
    assert!(
        !holder(&rt).unwrap().1,
        "a clicked row drew a ring on the button"
    );
}

/// The Focus page with Flows in place of its Board and of the Alfonso pane
/// above it: a tall pane and a short one in the page's group. Every
/// Alfonso's flows are read, as are the group's Alfonso's, as `read` says.
/// Gives the group's Alfonso, then the tall pane and the short one.
fn focus_with_flows(
    rt: &mut Runtime<App>,
    read: impl FnOnce(&str) -> Result<(Overview, Vec<String>), String>,
) -> (String, u64, u64) {
    rt.update(|s, _| s.show_view_keyed("Focus"));
    settle(rt, 3);
    let root = rt.state.view_of(crate::state::FIRST).root.clone();
    let [(_, agent)] = &root.groups()[..] else {
        panic!("the Focus page holds one group");
    };
    let agent = agent.clone();
    assert!(
        rt.state.agent(&agent).is_some(),
        "the group holds a known Fonso"
    );
    let pane = |kind| pane_id(rt, kind);
    let (tall, short) = (pane(Component::Board), pane(Component::Alfonso));
    let answer = read(&agent);
    let group = agent.clone();
    rt.update(move |s, _| {
        let mut root = root;
        assert!(root.set_component(tall, Component::Flows));
        assert!(root.set_component(short, Component::Flows));
        s.set_shown_root(root);
        let every: Value = serde_json::from_slice(COPIES).unwrap();
        s.data.flows.apply_list(None, flows::overview(&every));
        s.data.flows.apply_list(Some(group), answer);
        s.data.flows.templates = Some(flows::templates(&serde_json::from_slice(CATALOG).unwrap()));
        s.model.source = Source::Live;
    });
    (agent, tall, short)
}

/// Basal's reply for one Alfonso's flows: one for every Alfonso, its own and
/// its workspace's.
fn by_agent(_: &str) -> Result<(Overview, Vec<String>), String> {
    flows::overview(&serde_json::from_slice(BY_AGENT).unwrap())
}

#[test]
fn a_flows_pane_in_a_group_lists_its_alfonsos_flows_with_no_picker_or_templates() {
    let mut rt = window_of((1728., 1080.));
    let (_, tall, short) = focus_with_flows(&mut rt, by_agent);
    let row = |pane: u64, id: &str| format!("flow-{pane}-{id}");
    // Both panes draw a list, whichever list it is.
    until(&mut rt, |rt| {
        rect_of(rt, &list_key(tall)).is_some() && rect_of(rt, &list_key(short)).is_some()
    });
    for pane in [tall, short] {
        for absent in [
            controls::scope_key(pane),
            format!("flows-{pane}-tab-Flows"),
            format!("flows-{pane}-tab-Templates"),
            // Every Alfonso's list holds these groups; this Alfonso's
            // doesn't.
            format!("flows-{pane}-group-phone-template"),
            format!("flows-{pane}-group-phone-persona"),
        ] {
            assert!(rect_of(&rt, &absent).is_none(), "{absent} is drawn");
        }
    }
    assert!(top_of(&rt, rules::EVERY_ALFONSO).is_none());
    assert!(top_of(&rt, "Templates").is_none());
    // The short pane gives the room of its search and state filter to its
    // list once it knows its height.
    until(&mut rt, |rt| {
        rect_of(rt, &row(tall, "flow-phone-workspace")).is_some()
            && rect_of(rt, &row(short, "flow-phone-global")).is_some()
            && rect_of(rt, &controls::search_key(short)).is_none()
    });
    for control in [
        controls::search_key(tall),
        format!("flows-{tall}-filter-All"),
    ] {
        assert!(rect_of(&rt, &control).is_some(), "{control} is missing");
    }
    assert!(rect_of(&rt, &format!("flows-{short}-filter-All")).is_none());
    // A press picks the flow, as a press in the Flows place does.
    let owned = rect_of(&rt, &row(tall, "flow-phone-owned")).unwrap();
    click(&mut rt, owned);
    until(&mut rt, |rt| {
        rt.state.data.flows.picked.as_deref() == Some("flow-phone-owned")
    });
}

#[test]
fn a_flows_pane_in_a_group_with_no_flows_says_so_in_the_empty_look() {
    let mut rt = window_of((1728., 1080.));
    let none = |_: &str| {
        Ok((
            Overview {
                as_of: 0,
                flows: Vec::new(),
                membership_unknown: false,
                ..Overview::default()
            },
            Vec::new(),
        ))
    };
    let (agent, _, _) = focus_with_flows(&mut rt, none);
    let name = rt.state.agent(&agent).unwrap().name.clone();
    let line = format!("Automations that run for {name} show here.");
    // The short pane says the look's one line instead.
    let short = format!("{name} has no automations.");
    until(&mut rt, |rt| {
        top_of(rt, &line).is_some() && top_of(rt, &short).is_some()
    });
    assert!(top_of(&rt, "No automations yet").is_some());
    assert!(top_of(&rt, "No automations installed").is_none());
}

#[test]
fn a_shortcut_cannot_reverse_a_persona_switch_before_redraw() {
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    keys_to_details(&mut rt);
    settle(&mut rt, 2);
    rt.update(|s, _| land_persona_list(&mut s.data, off));
    assert!(top_of(&rt, "Turn off for Sage").is_some());
    press(&mut rt, Key::Text("t".into()));
    rt.key_up(KeyEvent {
        key: Key::Text("t".into()),
        mods: Mods::default(),
    });
    rt.frame(0.);
    assert!(summaries(&mut rt).is_empty());
    assert!(prefrontal.sent().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    until(&mut rt, |rt| top_of(rt, "Turn on for Sage").is_some());
    press(&mut rt, Key::Text("t".into()));
    assert_eq!(
        summaries(&mut rt),
        [("Turn the automation Calendar on".to_owned(), false)]
    );
    assert!(prefrontal.sent().is_empty());
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(prefrontal.sent(), turned(false));
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
}

#[test]
fn a_persona_shortcut_cannot_send_the_opposite_action_before_the_window_draws_it() {
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    keys_to_details(&mut rt);
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Turn off for Sage").is_some());
    rt.update(|s, _| land_persona_list(&mut s.data, off));
    assert!(top_of(&rt, "Turn off for Sage").is_some());
    physical_t(&mut rt);
    assert!(
        prefrontal.sent().is_empty(),
        "the undrawn action ran: {:?}",
        prefrontal.sent()
    );
    assert!(crate::gate::take_attempted().is_empty());
    until(&mut rt, |rt| top_of(rt, "Turn on for Sage").is_some());
    physical_t(&mut rt);
    assert_eq!(prefrontal.sent(), turned(false));
    assert!(summaries(&mut rt).is_empty());
}

#[test]
fn a_queued_persona_change_cannot_reverse_a_shortcut_in_the_same_frame() {
    let prefrontal = Prefrontal::default();
    let (mut rt, _link) = live_persona_window(&prefrontal);
    keys_to_details(&mut rt);
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Turn off for Sage").is_some());
    queue(&rt, |data| land_persona_list(data, off));
    physical_t(&mut rt);
    assert!(
        prefrontal.sent().is_empty(),
        "the undrawn action ran: {:?}",
        prefrontal.sent()
    );
    assert!(crate::gate::take_attempted().is_empty());
    until(&mut rt, |rt| top_of(rt, "Turn on for Sage").is_some());
    physical_t(&mut rt);
    assert_eq!(prefrontal.sent(), turned(false));
}

#[test]
fn a_persona_switch_press_does_not_transfer_to_a_new_copy_or_action_on_redraw() {
    check_held_switch(&["identical", "version", "title"]);
}

#[test]
fn a_held_click_cannot_reverse_a_persona_switch() {
    check_held_switch(&["turned off"]);
}

fn check_held_switch(cases: &[&str]) {
    let mut failures = Vec::new();
    for &case in cases {
        let prefrontal = Prefrontal::default();
        // Keep the Version fact on both draws so the button doesn't move.
        let mut rt = checked_persona_window(&prefrontal, |flow| {
            if case == "version" {
                flow["version"] = 1.into();
            }
        });
        let key = switch_key(&rt);
        let [x, y, w, h] = rect_of(&rt, &key).unwrap();
        let (x, y) = (x + w * 0.4, y + h * 0.5);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        assert!(prefrontal.sent().is_empty());
        rt.update(|s, _| match case {
            "version" => land_calendar(&mut s.data, |flow| flow["version"] = 2.into()),
            "title" => land_template(&mut s.data, Some("Diary")),
            "turned off" => land_persona_list(&mut s.data, off),
            _ => land_calendar(&mut s.data, |_| {}),
        });
        settle(&mut rt, 4);
        let now_off = case == "turned off";
        let button = if now_off {
            "Turn on for Sage"
        } else {
            "Turn off for Sage"
        };
        assert!(top_of(&rt, button).is_some(), "{case}");
        if case == "title" {
            assert!(top_of(&rt, "Diary").is_some());
        }
        let [a, b, width, height] = rect_of(&rt, &key).unwrap();
        assert!(
            (a..a + width).contains(&x) && (b..b + height).contains(&y),
            "{case}: ({x}, {y}) no longer hits {a}, {b}, {width}, {height}"
        );
        rt.pointer_up(x, y);
        rt.frame(0.);
        assert!(summaries(&mut rt).is_empty());
        if case == "identical" {
            assert_eq!(prefrontal.sent(), turned(true));
        } else if !prefrontal.sent().is_empty() {
            failures.push((case, prefrontal.sent()));
        } else {
            assert!(crate::gate::take_attempted().is_empty());
            rt.update(|s, _| s.gate_clock += 1.);
            press_control(&mut rt, &key);
            assert_eq!(prefrontal.sent(), turned(!now_off), "{case} fresh press");
        }
    }
    assert!(
        failures.is_empty(),
        "the replacement acted on release: {failures:?}"
    );
}

/// What the check says for turning Sage's calendar off.
const TURN_OFF: &str = "Turn the automation Calendar off";

/// Queues a change from the connection; the window's next poll takes it.
fn queue(rt: &Runtime<App>, change: impl FnOnce(&mut Data) + Send + 'static) {
    rt.state.live.as_ref().unwrap().queue_for_test(change);
}

/// Names Sage in the fleet's own list, through the identity reply a live
/// window builds its model from.
fn name_sage(data: &mut Data) {
    name_in_fleet(data, SAGE, "Sage");
}

/// Has the fleet's own list hold the Alfonso `id` alone, named `name`.
fn name_in_fleet(data: &mut Data, id: &str, name: &str) {
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
    let fixture: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let mut reply = fixture[0]["reply"]["result"].clone();
    let mut row = reply["agents"][2].clone();
    row["agentId"] = json!(id);
    row["displayName"] = json!(name);
    reply["agents"] = json!([row]);
    let reply: AgentFleetIdentityReply = serde_json::from_value(reply).unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("expected {name}'s identity")
    };
    data.fleet.replace(agents);
}

/// [`checked_persona_window`] with a connection that takes queued arrivals,
/// as a live window's does, and Sage named in the fleet's own list, which
/// the window builds its model from once something arrives.
fn live_persona_window(prefrontal: &Prefrontal) -> (Runtime<App>, LinkControl) {
    let mut rt = checked_persona_window(prefrontal, |_| {});
    let (live, link) = LinkControl::start();
    rt.update(move |s, _| *s.live = Some(live));
    link.attempt()
        .send(Link::Connected {
            modules: 4,
            ready: 4,
        })
        .unwrap();
    link.wait_for_wake();
    rt.frame(0.);
    queue(&rt, name_sage);
    settle(&mut rt, 4);
    assert!(rt.state.data.link.is_connected());
    until(&mut rt, |rt| top_of(rt, "Turn off for Sage").is_some());
    (rt, link)
}

/// Sage's override of the calendar, as the window keeps how its last
/// change stands.
fn calendar_write() -> (String, String) {
    (SAGE.into(), "sample-calendar".into())
}

/// Use the actual disabled row: the service changes which direction the
/// switch permits along with the state it reports.
fn off(row: &mut Value) {
    let disabled = include_bytes!("../../../fixtures/persona-flows-v1/list-after-disable.json");
    let reply: Value = serde_json::from_slice(&pinned_reply(disabled)).unwrap();
    *row = reply["result"]["flows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|other| other["package"] == row["package"])
        .expect("the calendar after Turn off")
        .clone();
}

// The person's own click or T key turns the flow off at once. A screen
// reader's press, and the T key with no physical key behind it, each ask
// one computer check and pass nothing at the gate before its answer.
#[test]
fn each_kind_of_press_on_a_persona_switch_asks_one_check_or_turns_it_at_once() {
    for case in ["pointer", "physical key", "logical key", "screen reader"] {
        let prefrontal = Prefrontal::default();
        let mut rt = checked_persona_window(&prefrontal, |_| {});
        let key = switch_key(&rt);
        if case.ends_with("key") {
            keys_to_details(&mut rt);
        }
        match case {
            "pointer" => press_control(&mut rt, &key),
            "physical key" => physical_t(&mut rt),
            "logical key" => press(&mut rt, Key::Text("t".into())),
            _ => assistive_switch(&mut rt),
        }
        if matches!(case, "pointer" | "physical key") {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_eq!(
                crate::gate::take_authorized(),
                [switch_operation(true)],
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [Press::Direct], "{case}");
        } else {
            assert_eq!(summaries(&mut rt), [(TURN_OFF.to_owned(), false)], "{case}");
            assert_eq!(crate::gate::take_attempted(), [], "{case}");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert!(prefrontal.sent().is_empty(), "{case} sent first");
            assert!(answer(&mut rt, 0, confirmed()));
            rt.frame(0.);
            assert_eq!(
                crate::gate::take_authorized(),
                [switch_operation(true)],
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        }
        assert_eq!(prefrontal.sent(), turned(true), "{case}");
        settle(&mut rt, 6);
        assert_eq!(prefrontal.sent(), turned(true), "{case} sent again");
        assert!(summaries(&mut rt).len() <= 1, "{case}");
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// The check names the flow by the title its details show when that title
// is safe to say: for a persona flow its package's template title, not the
// flow's own, or Basal's name for it. It names it as the selected flow when
// that title is unsafe, or when the details show only the flow's id. A
// switch that turns the flow back on says so.
#[test]
fn a_persona_switch_check_names_the_flow_by_its_safe_title_or_as_the_selected_flow() {
    for (case, expected) in [
        ("safe", TURN_OFF),
        ("a template title", "Turn the automation Team calendar off"),
        ("runs of spaces", "Turn the automation Morning calendar off"),
        ("a displayed name", "Turn the automation Standup notes off"),
        ("a slash", "Turn the selected automation off"),
        ("a line break", "Turn the selected automation off"),
        ("only the id", "Turn the selected automation off"),
        ("off already", "Turn the automation Calendar on"),
    ] {
        let prefrontal = Prefrontal::default();
        let mut rt = checked_persona_window(&prefrontal, |flow| {
            if case == "a displayed name" {
                flow["name"] =
                    json!({"text": "Standup notes", "parts": [{"text": "Standup notes"}]});
            }
        });
        rt.update(|s, _| match case {
            "a template title" => land_template(&mut s.data, Some("Team calendar")),
            "runs of spaces" => land_template(&mut s.data, Some(" Morning \u{a0} calendar ")),
            "a slash" => land_template(&mut s.data, Some("Calendar/work")),
            "a line break" => land_template(&mut s.data, Some("Calendar\nwork")),
            "only the id" => land_template(&mut s.data, None),
            "off already" => land_persona_list(&mut s.data, off),
            _ => {}
        });
        settle(&mut rt, 4);
        if case == "off already" {
            until(&mut rt, |rt| top_of(rt, "Turn on for Sage").is_some());
        }
        assistive_switch(&mut rt);
        assert_eq!(summaries(&mut rt), [(expected.to_owned(), false)], "{case}");
        assert!(prefrontal.sent().is_empty(), "{case}");
    }
}

// A switch drawn before its flow's copy changed under the same id (a first
// version, a new title), or before the agent it names was renamed, does
// nothing when pressed before the window draws again, though the change it
// would send is the same; the switch drawn after the change acts.
#[test]
fn a_persona_switch_drawn_before_its_flow_changed_asks_and_sends_nothing() {
    for (case, assistive) in [
        ("a first version", true),
        ("a new title", true),
        ("the agent renamed", true),
        ("a first version", false),
    ] {
        let prefrontal = Prefrontal::default();
        let mut rt = checked_persona_window(&prefrontal, |_| {});
        let key = switch_key(&rt);
        rt.update(|s, _| match case {
            "a first version" => land_calendar(&mut s.data, |flow| flow["version"] = 0.into()),
            "a new title" => land_template(&mut s.data, Some("Diary")),
            _ => s.model.agents[0].name = "Sage Two".into(),
        });
        if assistive {
            assert!(rt.accessibility_action(&key, Action::Click, None));
        } else {
            // The click reaches the switch as drawn before the change: the
            // window hasn't drawn since.
            let [x, y, w, h] = rect_of(&rt, &key).unwrap();
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
        }
        rt.frame(0.);
        assert_eq!(summaries(&mut rt), [], "{case}: the old switch asked");
        assert_eq!(crate::gate::take_attempted(), [], "{case}");
        assert!(prefrontal.sent().is_empty(), "{case}: the old switch sent");
        settle(&mut rt, 4);
        if case == "the agent renamed" {
            until(&mut rt, |rt| top_of(rt, "Turn off for Sage Two").is_some());
        }
        if assistive {
            assistive_switch(&mut rt);
            let summary = if case == "a new title" {
                "Turn the automation Diary off"
            } else {
                TURN_OFF
            };
            assert_eq!(summaries(&mut rt), [(summary.to_owned(), false)], "{case}");
            assert!(answer(&mut rt, 0, confirmed()));
            rt.frame(0.);
        } else {
            press_control(&mut rt, &key);
        }
        assert_eq!(prefrontal.sent(), turned(true), "{case}");
        assert_eq!(
            crate::gate::take_authorized(),
            [switch_operation(true)],
            "{case}"
        );
    }
}

// A check waiting on the switch ends, silently and sending nothing, once
// the switch goes busy with another change, is no longer offered, would
// send the other change or names its agent differently, or once the flow's
// copy or its title changes. The same reads landing again, or another
// agent's list changing, leave it to finish.
#[test]
fn a_switch_gone_busy_withdrawn_or_changed_ends_its_check_but_the_same_reads_do_not() {
    for case in [
        "busy",
        "withdrawn",
        "turned off elsewhere",
        "a new version",
        "retitled",
        "the agent renamed",
        "the same reads again",
        "another agent's list",
    ] {
        let prefrontal = Prefrontal::default();
        let mut rt = checked_persona_window(&prefrontal, |_| {});
        assistive_switch(&mut rt);
        assert_eq!(summaries(&mut rt), [(TURN_OFF.to_owned(), false)]);
        rt.update(|s, _| match case {
            "busy" => {
                s.data
                    .flows
                    .persona_writes
                    .insert(calendar_write(), PersonaWrite::Sending);
            }
            "withdrawn" => land_persona_list(&mut s.data, |row| {
                row["can_turn_off"] = false.into();
            }),
            "turned off elsewhere" => land_persona_list(&mut s.data, off),
            "a new version" => land_calendar(&mut s.data, |flow| flow["version"] = 3.into()),
            "retitled" => land_template(&mut s.data, Some("Diary")),
            "the agent renamed" => s.model.agents[0].name = "Sage Two".into(),
            "the same reads again" => {
                land_calendar(&mut s.data, |_| {});
                land_persona_list(&mut s.data, |_| {});
            }
            _ => {
                s.data.flows.personas.insert(
                    "agent_other".into(),
                    Err(persona_flows::Failure::Unanswered),
                );
            }
        });
        rt.frame(0.);
        let holds = matches!(case, "the same reads again" | "another agent's list");
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        settle(&mut rt, 4);
        if holds {
            assert_eq!(prefrontal.sent(), turned(true), "{case}");
            assert_eq!(
                crate::gate::take_authorized(),
                [switch_operation(true)],
                "{case}"
            );
        } else {
            assert!(prefrontal.sent().is_empty(), "{case} sent");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// Two arrivals taken in one poll, the first changing the switch or its flow
// and the second putting it back, still end the check. The same reads
// arriving again, or another agent's list arriving, leave it to finish.
#[test]
fn a_switch_changed_and_put_back_within_one_batch_of_arrivals_ends_its_check() {
    for case in [
        "busy",
        "turned off elsewhere",
        "a new version",
        "retitled",
        "the agent renamed",
        "the same reads again",
        "another agent's list",
    ] {
        let prefrontal = Prefrontal::default();
        let (mut rt, _link) = live_persona_window(&prefrontal);
        assistive_switch(&mut rt);
        assert_eq!(summaries(&mut rt), [(TURN_OFF.to_owned(), false)]);
        match case {
            "busy" => {
                queue(&rt, |data| {
                    data.flows
                        .persona_writes
                        .insert(calendar_write(), PersonaWrite::Sending);
                });
                queue(&rt, |data| {
                    data.flows.persona_writes.remove(&calendar_write());
                });
            }
            "turned off elsewhere" => {
                queue(&rt, |data| land_persona_list(data, off));
                queue(&rt, |data| land_persona_list(data, |_| {}));
            }
            "a new version" => {
                queue(&rt, |data| {
                    land_calendar(data, |flow| flow["version"] = 2.into())
                });
                queue(&rt, |data| land_calendar(data, |_| {}));
            }
            "retitled" => {
                queue(&rt, |data| land_template(data, Some("Diary")));
                queue(&rt, |data| land_template(data, Some("Calendar")));
            }
            "the agent renamed" => {
                queue(&rt, |data| {
                    data.fleet.agents.get_mut(SAGE).unwrap().display_name = "Interim name".into();
                });
                queue(&rt, |data| {
                    data.fleet.agents.get_mut(SAGE).unwrap().display_name = "Sage".into();
                });
            }
            "the same reads again" => {
                queue(&rt, |data| land_calendar(data, |_| {}));
                queue(&rt, |data| land_persona_list(data, |_| {}));
            }
            _ => queue(&rt, |data| {
                data.flows.personas.insert(
                    "agent_other".into(),
                    Err(persona_flows::Failure::Unanswered),
                );
            }),
        }
        rt.frame(0.);
        assert!(top_of(&rt, "Turn off for Sage").is_some(), "{case}");
        let holds = matches!(case, "the same reads again" | "another agent's list");
        assert_eq!(
            recorder(&mut rt).asks[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        assert_eq!(answer(&mut rt, 0, confirmed()), holds, "{case}");
        settle(&mut rt, 4);
        if holds {
            assert_eq!(prefrontal.sent(), turned(true), "{case}");
            assert_eq!(
                crate::gate::take_authorized(),
                [switch_operation(true)],
                "{case}"
            );
        } else {
            assert!(prefrontal.sent().is_empty(), "{case} sent");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A flow named with a time is worded again when the day turns (“tomorrow”
// becomes the day itself) while its switch's check waits. Its name is the
// same, so the check still sends, with the words it was asked in.
#[test]
fn a_persona_flow_named_for_a_new_day_while_its_check_waits_still_turns_off() {
    const HOUR: i64 = 3_600_000;
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    let now = rt.state.fleet_model().now;
    rt.update(move |s, _| {
        land_calendar(&mut s.data, |flow| {
            flow["name"] = json!({
                "text": "Remind Alma",
                "parts": [{"text": "Remind Alma at "}, {"time_ms": now + 36 * HOUR}],
            });
        })
    });
    settle(&mut rt, 4);
    assistive_switch(&mut rt);
    let (summary, _) = summaries(&mut rt).remove(0);
    let title = summary
        .strip_prefix("Turn the automation ")
        .and_then(|rest| rest.strip_suffix(" off"))
        .unwrap()
        .to_owned();
    assert!(title.starts_with("Remind Alma at "), "{summary}");
    assert!(top_of(&rt, &title).is_some(), "the details show {title}");
    rt.update(|s, _| {
        // The app's clock and the model's both move a day on.
        let later = now + 24 * HOUR;
        s.test_clock = Some(Rc::new(Cell::new(later)));
        s.model.now = later;
    });
    settle(&mut rt, 4);
    assert!(
        top_of(&rt, &title).is_none(),
        "the day turned but the details still say {title}"
    );
    assert!(answer(&mut rt, 0, confirmed()));
    rt.frame(0.);
    assert_eq!(prefrontal.sent(), turned(true));
    assert_eq!(summaries(&mut rt), [(summary, false)]);
    assert_eq!(spoken(&mut rt), []);
}

// The person's own click on the switch while its check waits ends the check
// and turns the flow off once; the check's answer then does nothing.
#[test]
fn a_click_on_the_switch_while_its_check_waits_ends_the_check_and_sends_once() {
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    assistive_switch(&mut rt);
    let key = switch_key(&rt);
    press_control(&mut rt, &key);
    assert!(recorder(&mut rt).asks[0].cancelled());
    assert_eq!(crate::gate::take_authorized(), [switch_operation(true)]);
    assert_eq!(admitted(&mut rt), [Press::Direct]);
    assert_eq!(prefrontal.sent(), turned(true));
    assert!(
        !answer(&mut rt, 0, confirmed()),
        "the old check still waited"
    );
    settle(&mut rt, 6);
    assert_eq!(prefrontal.sent(), turned(true), "the answer sent again");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(spoken(&mut rt), []);
}

// A declined check says so and sends nothing; the switch still works, and
// a fresh press asks again and sends once confirmed.
#[test]
fn after_a_declined_switch_check_a_fresh_press_asks_again_and_turns_it_off() {
    let prefrontal = Prefrontal::default();
    let mut rt = checked_persona_window(&prefrontal, |_| {});
    assistive_switch(&mut rt);
    let declined = Outcome::Declined {
        reason: "person".into(),
        retry_after_ms: None,
    };
    assert!(answer(&mut rt, 0, declined));
    rt.frame(0.);
    let first = rt.state.windows.first_id();
    assert_eq!(spoken(&mut rt), [(first, "Action cancelled.")]);
    assert!(prefrontal.sent().is_empty());
    assert_eq!(crate::gate::take_authorized(), []);
    settle(&mut rt, 4);
    assistive_switch(&mut rt);
    assert_eq!(
        summaries(&mut rt),
        [(TURN_OFF.to_owned(), false), (TURN_OFF.to_owned(), false)]
    );
    assert!(answer(&mut rt, 1, confirmed()));
    rt.frame(0.);
    assert_eq!(prefrontal.sent(), turned(true));
    assert_eq!(crate::gate::take_authorized(), [switch_operation(true)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
}
