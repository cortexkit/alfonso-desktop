//! The Flows page with a paired computer beside this one: what is read from
//! it, and that a press on one of its flows goes to it alone, once or not at
//! all. The computer is a recorder over a made-up link, which answers with
//! Basal's recorded replies.

use alfonso_core::gate::Gate;
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use alfonso_core::wire::flows::{self, Toggle};
use rune::{ElementInfo, Key, KeyEvent, Mods};

use super::paired_reads::*;
use super::place_writes::physical;
use super::{click, rect_of, settle};
use crate::source::reach::fake::Recorder;
use crate::state::App;
use crate::views::Component;
use rune::Runtime;
use serde_json::{Value, json};
use std::sync::Arc;

const ID: &str = "flow-phone-owned";
const WATCH: &str = "flow.overview_watch";
const OVERVIEW: &str = "flow.overview";
const PAUSE: &str = "flow.disable";
const RESUME: &str = "flow.enable";
const UNINSTALL: &str = "flow.uninstall";

fn recorded(name: &str) -> Value {
    let text = match name {
        "overview" => include_str!("../../fixtures/flows-phone-v1.13/overview.json"),
        "details" => include_str!("../../fixtures/flows-phone-v1.13/details.json"),
        "pause" => include_str!("../../fixtures/flows-phone-v1.13/pause-desktop.json"),
        "resume" => include_str!("../../fixtures/flows-phone-v1.13/resume-desktop.json"),
        "uninstall" => include_str!("../../fixtures/flows-phone-v1.13/uninstall.json"),
        "templates" => include_str!("../../fixtures/flows-phone-v1.13/templates.json"),
        "not permitted" => {
            include_str!("../../fixtures/flows-phone-v1/refusal-overview-not-permitted.json")
        }
        "watch snapshot" => {
            include_str!("../../fixtures/flows-overview-watch-v2/snapshot.json")
        }
        "watch changes" => include_str!("../../fixtures/flows-overview-watch-v2/changes.json"),
        other => panic!("no recording {other}"),
    };
    serde_json::from_str(text).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The answer to a single request as the module gives it, inside `result`.
fn wrapped(name: &str) -> Vec<u8> {
    bytes(&json!({ "result": recorded(name) }))
}

/// The recorded overview with the flow under test standing as `state`.
fn overview(state: &str, allowed: &[&str]) -> Value {
    let mut list = recorded("overview");
    let rows = list["flows"].as_array_mut().unwrap();
    let row = rows.iter_mut().find(|row| row["flow_id"] == ID).unwrap();
    row["state"] = state.into();
    row["allowed_actions"] = json!(allowed);
    list
}

/// The overview as the watch's frame.
fn frame(list: &Value, digest: &str) -> Vec<u8> {
    bytes(&json!({"frame": "snapshot", "digest": digest, "body": list}))
}

/// A paired computer whose Automations gives the recorded flows, the same
/// ids this computer's own list has.
fn workshop() -> Arc<Recorder> {
    let workshop = Recorder::new();
    let list = overview("enabled", &["pause", "uninstall"]);
    workshop
        .events(WATCH, vec![frame(&list, "first")])
        .reply(OVERVIEW, bytes(&json!({ "result": list })))
        .reply("flow.details", wrapped("details"))
        .reply("flow.templates", wrapped("templates"))
        .reply(PAUSE, wrapped("pause"))
        .reply(RESUME, wrapped("resume"))
        .reply(UNINSTALL, wrapped("uninstall"));
    workshop
}

/// The Flows page, with this computer's own list held and `links` paired.
fn page(links: &[(&str, &str, Option<&Arc<Recorder>>)]) -> Paired {
    starting_on("Flows", links)
}

fn starting_on(first: &'static str, links: &[(&str, &str, Option<&Arc<Recorder>>)]) -> Paired {
    let paired: Vec<(&str, &str)> = links.iter().map(|(id, member, _)| (*id, *member)).collect();
    let links: Vec<_> = links
        .iter()
        .map(|(id, _, link)| ((*id).to_owned(), link.map(|link| link.link())))
        .collect();
    let mut w = window_with(move |s, _| {
        s.data.links.stand_in(&paired, links);
        let devices = paired.iter().map(|(fingerprint, _)| Device {
            fingerprint: (*fingerprint).into(),
            name: Some("Workshop".into()),
            class: "computer".into(),
            tunnel: "established".into(),
            ..Device::default()
        });
        s.data.computers.inventory = Some(Inventory {
            devices: devices.collect(),
            ..Inventory::default()
        });
        let own = overview("enabled", &["pause", "uninstall"]);
        s.data.flows.apply_list(None, flows::overview(&own));
        s.show_view_keyed(first);
    });
    w.rt.window_focus(true);
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w
}

fn with_workshop(workshop: &Arc<Recorder>) -> Paired {
    let mut w = page(&[(WORKSHOP, WORKSHOP_BOX, Some(workshop))]);
    w.until("the other computer's rows", |rt| {
        find(rt, &row(rt, Some(WORKSHOP), ID)).is_some()
    });
    w
}

fn pane(rt: &Runtime<App>, wanted: Component) -> u64 {
    let panes = rt.state.shown_panes(crate::state::FIRST);
    let mut found = panes.iter().filter(|(_, kind)| *kind == wanted);
    found.next().expect("the pane is shown").0
}

/// The key of the row of flow `id` on `computer`.
fn row(rt: &Runtime<App>, computer: Option<&str>, id: &str) -> String {
    let key = alfonso_core::panes::flows::flow_key(computer, id);
    format!("flow-{}{key}", pane(rt, Component::Flows))
}

fn find(rt: &Runtime<App>, key: &str) -> Option<ElementInfo> {
    let mut elements = rt.elements().into_iter();
    elements.find(|e| !e.exiting && e.key.as_deref() == Some(key))
}

fn press(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
}

fn tap(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    tap(rt, Key::Text(letter.into()));
}

/// The key x as a keyboard sends it: the second press of an Uninstall that
/// comes any other way asks the computer's own check first.
fn press_x(rt: &mut Runtime<App>) {
    physical(rt, 'x', true, false);
    physical(rt, 'x', false, false);
    rt.frame(0.);
}

/// Picks the flow on the other computer and gives its details the keyboard.
fn open_there(w: &mut Paired) {
    let key = row(&w.rt, Some(WORKSHOP), ID);
    press(&mut w.rt, &key);
    w.until("the flow in full", |rt| {
        there(rt).flows.details.contains_key(ID)
    });
    focus_details(&mut w.rt);
    assert!(drawn(&w.rt, "On Workshop"));
}

fn focus_details(rt: &mut Runtime<App>) {
    let details = crate::holder::pane_key(pane(rt, Component::FlowDetails));
    rt.update(|_, tx| tx.focus(details, false));
    settle(rt, 2);
}

fn there(rt: &Runtime<App>) -> &flows::There {
    rt.state.data.flows_there(WORKSHOP).expect("its store")
}

/// The changes `computer` was sent, each a method and the flow it named.
fn writes(computer: &Recorder) -> Vec<(String, String)> {
    let asked = computer.asked().into_iter();
    asked
        .filter(|asked| asked.write)
        .map(|asked| {
            let id = asked.params["flow_id"].as_str().unwrap().to_owned();
            (asked.method, id)
        })
        .collect()
}

fn sent(method: &str) -> (String, String) {
    (method.into(), ID.into())
}

/// Two computers hold a flow of the same id, and every button is pressed on
/// the other computer's: each press goes there once, and nothing of this
/// computer's own flow moves. All of it by the keyboard but the pick.
#[test]
fn each_button_on_another_computers_flow_goes_there_alone_and_once() {
    let workshop = workshop();
    let live = workshop.live_events(WATCH);
    let first = overview("enabled", &["pause", "uninstall"]);
    live.send(frame(&first, "first")).unwrap();
    let mut w = with_workshop(&workshop);
    open_there(&mut w);

    letter(&mut w.rt, "p");
    assert_eq!(there(&w.rt).flows.toggling(ID), Some(Toggle::Pause));
    assert_eq!(w.rt.state.data.flows.toggling(ID), None);
    letter(&mut w.rt, "p");
    w.until("the pause", |_| !writes(&workshop).is_empty());
    let spent = crate::gate::take_authorized();
    assert_eq!(spent.len(), 1);
    assert_eq!((spent[0].kind, &*spent[0].choice), (PAUSE, "pause"));
    assert!(
        spent[0].target.contains(WORKSHOP) && spent[0].target.contains(ID),
        "the press names the computer: {}",
        spent[0].target
    );
    let paused = overview("disabled", &["resume", "uninstall"]);
    live.send(frame(&paused, "second")).unwrap();
    w.until("Resume", |rt| drawn(rt, "Resume"));
    assert_eq!(writes(&workshop), [sent(PAUSE)]);

    letter(&mut w.rt, "p");
    w.until("the resume", |_| writes(&workshop).len() == 2);
    live.send(frame(&first, "third")).unwrap();
    w.until("Pause again", |rt| {
        there(rt).flows.toggling(ID).is_none() && drawn(rt, "Pause")
    });

    press_x(&mut w.rt);
    assert!(there(&w.rt).flows.armed.is_some());
    assert!(w.rt.state.data.flows.armed.is_none());
    assert!(drawn(&w.rt, "Press again to uninstall"));
    assert_eq!(writes(&workshop).len(), 2, "the first press sends nothing");
    press_x(&mut w.rt);
    w.until("the uninstall", |_| writes(&workshop).len() == 3);
    let mut gone = first.clone();
    let rows = gone["flows"].as_array_mut().unwrap();
    rows.retain(|row| row["flow_id"] != ID);
    live.send(frame(&gone, "fourth")).unwrap();
    w.until("the row gone there", |rt| {
        find(rt, &row(rt, Some(WORKSHOP), ID)).is_none()
    });
    let own = row(&w.rt, None, ID);
    assert!(
        find(&w.rt, &own).is_some(),
        "this computer's own flow stays"
    );
    w.idle();
    assert_eq!(
        writes(&workshop),
        [sent(PAUSE), sent(RESUME), sent(UNINSTALL)]
    );
    assert_eq!(writes(&w.here), []);
}

/// An Uninstall readied on one computer's flow is no first press for the
/// other's of the same id.
#[test]
fn a_readied_uninstall_is_let_go_when_the_other_computers_flow_is_picked() {
    let workshop = workshop();
    let mut w = with_workshop(&workshop);
    open_there(&mut w);
    press_x(&mut w.rt);
    assert!(there(&w.rt).flows.armed.is_some());
    let own = row(&w.rt, None, ID);
    press(&mut w.rt, &own);
    assert!(there(&w.rt).flows.armed.is_none());
    focus_details(&mut w.rt);
    assert!(drawn(&w.rt, "On ") && !drawn(&w.rt, "On Workshop"));
    press_x(&mut w.rt);
    assert!(w.rt.state.data.flows.armed.is_some());
    let key = row(&w.rt, Some(WORKSHOP), ID);
    press(&mut w.rt, &key);
    focus_details(&mut w.rt);
    press_x(&mut w.rt);
    w.idle();
    assert_eq!(writes(&workshop), [], "one press on each is no second one");
}

/// Between the draw and the press the computer is reached over another link:
/// nothing goes, and the flow says why.
#[test]
fn a_press_on_a_button_of_an_earlier_link_sends_nothing_and_says_so() {
    let workshop = workshop();
    let mut w = with_workshop(&workshop);
    open_there(&mut w);
    for key in ["p", "x"] {
        w.rt.update(|s, _| s.data.scene_paired(WORKSHOP));
        if key == "x" {
            press_x(&mut w.rt);
        } else {
            letter(&mut w.rt, key);
        }
        let words = "The connection to Workshop changed. Nothing was sent.";
        let said = there(&w.rt).flows.failed.clone();
        assert_eq!(said, Some((ID.into(), words.into())), "after {key}");
        assert!(drawn(&w.rt, words), "the flow says why");
        let link = [(WORKSHOP.to_owned(), Some(workshop.link()))];
        w.rt.update(|s, _| {
            s.data
                .change_flows(Some(WORKSHOP), |held| held.failed = None);
            s.data.links.stand_in(&[(WORKSHOP, WORKSHOP_BOX)], link);
        });
        w.until("the flow read over the next link", |rt| {
            there(rt).standing(&None) == flows::Standing::Current
        });
    }
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(writes(&workshop), []);
}

/// A computer that is lost keeps its rows and their details, says since when,
/// and takes no press.
#[test]
fn a_computer_that_stops_answering_keeps_its_rows_and_takes_no_press() {
    let workshop = workshop();
    let mut w = with_workshop(&workshop);
    open_there(&mut w);
    w.rt.update(|s, _| {
        let lost = [(WORKSHOP.to_owned(), None)];
        s.data.links.stand_in(&[(WORKSHOP, WORKSHOP_BOX)], lost);
    });
    w.until("the line under the list", |rt| {
        drawn(rt, "didn’t answer. Its automations are from")
    });
    let key = row(&w.rt, Some(WORKSHOP), ID);
    assert!(find(&w.rt, &key).is_some());
    assert!(drawn(&w.rt, "RECENT RUNS"), "the details stay");
    let toggle = format!("flow-{}-toggle", pane(&w.rt, Component::FlowDetails));
    assert!(find(&w.rt, &toggle).expect("still drawn").disabled);
    letter(&mut w.rt, "p");
    press_x(&mut w.rt);
    press_x(&mut w.rt);
    press(&mut w.rt, &toggle);
    w.idle();
    assert_eq!(writes(&workshop), []);
    assert!(crate::gate::take_authorized().is_empty());
}

/// Why a computer's flows aren't in the list, in four sentences told apart,
/// while this computer's own flows show at once.
#[test]
fn each_reason_for_missing_flows_has_its_own_line() {
    let refused = |body: &Value| PairedError::Refused {
        code: body["code"].as_str().unwrap().into(),
        message: String::new(),
        detail: None,
    };
    let not_permitted = recorded("not permitted")["error"].clone();
    let old = json!({"code": "unknown_method"});
    let cases = [
        (
            PairedError::Failed(PairedFailure::TimedOut),
            "Workshop didn’t answer. Its automations aren’t in this list.",
        ),
        (
            PairedError::NotSent(PairedFailure::ReadNotShared),
            "Workshop doesn’t share its automations with this computer.",
        ),
        (
            refused(&not_permitted),
            "Workshop doesn’t share its automations with this computer.",
        ),
        (
            refused(&old),
            "Update CortexKit on Workshop to see its automations here.",
        ),
    ];
    for (error, words) in cases {
        let workshop = Recorder::new();
        workshop.refuse_subscribe(WATCH, error.clone());
        workshop.answer_when(OVERVIEW, json!({}), Err(error));
        let mut w = page(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
        let own = row(&w.rt, None, ID);
        assert!(find(&w.rt, &own).is_some(), "this computer's flows wait");
        w.until(words, |rt| drawn(rt, words));
    }
    let mut w = page(&[]);
    w.idle();
    assert!(!drawn(&w.rt, " · on "), "one computer names none");
}

/// Nothing is asked of another computer until a page shows its flows, and its
/// watch is let go of when none does any more.
#[test]
fn another_computer_is_read_only_while_a_page_shows_its_flows() {
    let workshop = workshop();
    // Connecting draws the first frame. Starting on Flows would already
    // request its watch, which can reach the recorder after switching to Rooms.
    let mut w = starting_on("Rooms", &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    let about_flows = |workshop: &Recorder| {
        let asked = workshop.asked().into_iter();
        asked
            .filter(|asked| asked.method.starts_with("flow."))
            .count()
    };
    assert_eq!(about_flows(&workshop), 0);
    w.idle();
    assert_eq!(about_flows(&workshop), 0);
    w.rt.update(|s, _| s.show_view_keyed("Flows"));
    w.until("the other computer's rows", |rt| {
        find(rt, &row(rt, Some(WORKSHOP), ID)).is_some()
    });
    let watches = |workshop: &Recorder| {
        let asked = workshop.asked().into_iter();
        asked
            .filter(|asked| asked.watch && asked.method == WATCH)
            .count()
    };
    assert_eq!(watches(&workshop), 1);
    let open = workshop.watching();
    w.rt.update(|s, _| s.show_view_keyed("Rooms"));
    w.until("its watch closed", |_| workshop.watching() < open);
}

/// The recorded watch: a whole overview, then only the rows that changed.
#[test]
fn another_computers_watch_brings_only_what_changed() {
    let workshop = workshop();
    let live = workshop.live_events(WATCH);
    live.send(bytes(&recorded("watch snapshot"))).unwrap();
    let mut w = page(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    w.until("the first overview", |rt| {
        find(rt, &row(rt, Some(WORKSHOP), "flow-a")).is_some()
    });
    live.send(bytes(&recorded("watch changes"))).unwrap();
    w.until("the changed rows", |rt| {
        find(rt, &row(rt, Some(WORKSHOP), "flow-new")).is_some()
    });
    let unary = workshop.asked().into_iter();
    assert_eq!(unary.filter(|asked| asked.method == OVERVIEW).count(), 0);
}

/// A lost answer is settled by one read of that computer's list. The change
/// is never sent again.
#[test]
fn a_lost_answer_is_settled_by_a_read_and_never_sent_again() {
    let workshop = workshop();
    let gone = PairedError::Failed(PairedFailure::AnswerGone);
    workshop.replace_answer(PAUSE, json!({}), Err(gone.clone()));
    workshop.replace_answer(UNINSTALL, json!({}), Err(gone));
    let mut w = with_workshop(&workshop);
    open_there(&mut w);
    let paused = overview("disabled", &["resume", "uninstall"]);
    let list = bytes(&json!({ "result": paused }));
    workshop.replace_reply_when(OVERVIEW, json!({}), &list);
    letter(&mut w.rt, "p");
    w.until("the read back", |rt| drawn(rt, "Resume"));
    press_x(&mut w.rt);
    press_x(&mut w.rt);
    w.until("what became of it", |rt| {
        drawn(
            rt,
            "Workshop didn’t answer. The automation is still installed.",
        )
    });
    w.idle();
    assert_eq!(writes(&workshop), [sent(PAUSE), sent(UNINSTALL)]);
}

/// A picked Fonso of another computer reads that computer alone.
#[test]
fn a_picked_fonso_of_another_computer_shows_that_computers_flows_only() {
    let workshop = workshop();
    let mut w = with_workshop(&workshop);
    let agent = w.agent.clone();
    let link = workshop.clone();
    w.rt.update(|s, _| {
        place_elsewhere(
            s,
            &agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&link))],
            (WORKSHOP_BOX, "Workshop"),
        );
        s.data.decide_for_test(&agent);
        alfonso_core::panes::flows::change_scope(&mut s.data.flows, Some(agent.clone()));
    });
    w.until("that Fonso's flows", |rt| {
        find(rt, &row(rt, Some(WORKSHOP), ID)).is_some()
    });
    assert!(find(&w.rt, &row(&w.rt, None, ID)).is_none());
    let asked = workshop.asked();
    assert!(
        asked
            .iter()
            .any(|asked| { asked.method == WATCH && asked.params["agent_id"] == json!(agent) })
    );
}

/// A screen reader hears the computer with each row, a long name whole.
#[test]
fn each_row_says_its_computer() {
    let workshop = workshop();
    let w = with_workshop(&workshop);
    let there = find(&w.rt, &row(&w.rt, Some(WORKSHOP), ID)).unwrap();
    assert!(there.label.unwrap().contains("on Workshop"));
    let own = find(&w.rt, &row(&w.rt, None, ID)).unwrap();
    assert!(own.label.unwrap().contains("on "));
}

/// The Automations page in the details of a Fonso of another computer lists
/// its flows as that computer gives them, and asks this one for none.
#[test]
fn the_details_of_a_fonso_there_list_its_flows_from_there() {
    use crate::dialog::{Dialog, details, persona_config};
    use alfonso_core::panes::persona_config::Tab;

    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let samples: Value = serde_json::from_str(include_str!(
        "../../fixtures/agent-configuration-v1.5/samples.json"
    ))
    .unwrap();
    let mut list = overview("enabled", &["pause", "uninstall"]);
    let rows = list["flows"].as_array_mut().unwrap();
    let own = rows.iter_mut().find(|row| row["flow_id"] == ID).unwrap();
    own["owner"] = json!(agent);
    workshop
        .reply("agent.configuration", bytes(&samples["fresh"]["reply"]))
        .reply("flow.templates", wrapped("templates"))
        .events(WATCH, vec![frame(&list, "first")]);
    let mut w = window_with(|s, agent| {
        let computers = [(WORKSHOP, WORKSHOP_BOX, Some(&workshop))];
        place_elsewhere(s, agent, &computers, (WORKSHOP_BOX, "Workshop"));
    });
    w.until("the paired computer's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    w.until("the details", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
    w.rt.update(|s, tx| persona_config::scenes::on_tab(s, &agent, Tab::Flows, tx));
    let copy = format!("persona-config-flows-copy-{ID}");
    w.until("its flow", |rt| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref().is_some_and(|key| key.starts_with(&copy)))
    });
    let asked = workshop.asked();
    let read = |asked: &&crate::source::reach::fake::Asked| {
        asked.method == WATCH && asked.params["agent_id"] == json!(agent)
    };
    assert_eq!(asked.iter().filter(read).count(), 1);
    let here = w.here.asked();
    assert!(!here.iter().any(|asked| asked.method.starts_with("flow.")));
}
