//! The flow reads a "What it is made of" page asks for while it shows its
//! Flows tab: the overview of its Alfonso's flows, Basal's templates and
//! the persona's flow list. Each is read once for every window and pane
//! that wants it, only for an Alfonso this computer holds, and only while
//! the tab is in sight.

use std::collections::BTreeSet;
use std::sync::{Arc, atomic::Ordering};
use std::time::{Duration, Instant};

use alfonso_core::model::Source;
use alfonso_core::panes::flows as fleet;
use alfonso_core::panes::persona_config::Tab;
use alfonso_core::wire::Op;
use alfonso_core::wire::flows::{self, Scope};
use rune::{ElementInfo, Runtime};
use serde_json::{Value, json};

use super::{Demand, Live, replay::Replay};
use crate::dialog::persona_config::flow_scenes;
use crate::dialog::{Dialog, persona_config};
use crate::screen_tests::{click, labelled, rect_of, settle};
use crate::state::App;

#[path = "../../screen_tests/made_of_demand.rs"]
mod made_of_demand;

pub(super) type Request = (Op, Value);
pub(super) type Reply = Result<Vec<u8>, String>;

/// The overview watch's recorded first snapshot
/// (`fixtures/flows-phone-v1/overview-watch.json`), answered for any scope:
/// these tests are about which reads go out, not what the flows are.
pub(super) fn watch_reply() -> Reply {
    let fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/flows-phone-v1/overview-watch.json"
    ))
    .unwrap();
    Ok(serde_json::to_vec(&fixture["snapshot"]).unwrap())
}

/// Basal's recorded templates (`fixtures/flows-phone-v1/templates.json`),
/// inside the `result` Basal wraps every live reply in.
pub(super) fn templates_reply() -> Reply {
    let templates: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/flows-phone-v1/templates.json"
    ))
    .unwrap();
    Ok(serde_json::to_vec(&json!({ "result": templates })).unwrap())
}

/// Agent Coordination's recorded persona flow list
/// (`fixtures/persona-flows-v1/list.json`) as its route answers it, with
/// one field rewritten: `result.agent_id` names `agent`, so the list is
/// that Alfonso's.
pub(super) fn list_reply(agent: &str) -> Reply {
    let vector: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/persona-flows-v1/list.json"
    ))
    .unwrap();
    let mut reply = vector["reply"].clone();
    reply["result"]["agent_id"] = agent.into();
    Ok(serde_json::to_vec(&reply).unwrap())
}

pub(super) fn watch(agent: &str) -> Request {
    (
        Op::BasalFlowOverviewWatch,
        json!({ "agent_id": agent, "changes": true }),
    )
}

pub(super) fn templates() -> Request {
    (Op::BasalFlowTemplates, json!({}))
}

pub(super) fn list(agent: &str) -> Request {
    (Op::CorePersonaFlowsList, json!({ "agent": agent }))
}

fn overview(agent: &str) -> Request {
    (Op::BasalFlowOverview, json!({ "agent_id": agent }))
}

/// Basal's recorded overview of one Alfonso's flows
/// (`fixtures/flows-phone-v1/overview-by-agent.json`), inside the `result`
/// Basal wraps every live reply in.
fn overview_reply() -> Reply {
    let body: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/flows-phone-v1/overview-by-agent.json"
    ))
    .unwrap();
    Ok(serde_json::to_vec(&json!({ "result": body })).unwrap())
}

/// A window on the sample fleet whose flow reads go to a stand-in that
/// holds every request until the test answers it.
pub(super) struct Reads {
    pub(super) rt: Runtime<App>,
    pub(super) live: Live,
    pub(super) replay: Arc<Replay>,
}

impl Reads {
    pub(super) fn new() -> Self {
        Self::sized((1200., 800.))
    }

    fn sized(size: (f32, f32)) -> Self {
        let mut rt = crate::screen_tests::window_of(size);
        rt.update(|s, _| s.model.source = Source::Live);
        let replay = Replay::new(|_, _| None);
        let mut live = Live::for_avatar_benchmark(Arc::new(|| {}));
        live.flow_reads.replay = Some(replay.clone());
        Self { rt, live, replay }
    }

    /// The id of the sample fleet's Alfonso at `at`.
    pub(super) fn agent(&self, at: usize) -> String {
        self.rt.state.model.agents[at].id.clone()
    }

    /// Decides that `agent` is read through this computer, as the window's
    /// first read of it does.
    pub(super) fn hold_here(&mut self, agent: &str) {
        self.rt.update(|s, _| {
            s.data.places.by_agent.remove(agent);
            s.data.decide_for_test(agent);
        });
    }

    /// Puts `agent` on a paired computer: read through its link when
    /// `linked`, or waiting for that link.
    pub(super) fn hold_elsewhere(&mut self, agent: &str, linked: bool) {
        let home = ("opencode".to_owned(), "ses_studio_home".to_owned());
        self.rt
            .update(|s, _| s.data.scene_away(agent, "Studio", linked, &home));
    }

    /// Run `act` in the named window. `None` selects the first window.
    pub(super) fn in_window(
        &mut self,
        window: Option<&str>,
        act: impl FnOnce(&mut App, &mut rune::Tx),
    ) {
        self.rt.set_window_key(window);
        self.rt.update(act);
        self.rt.set_window_key(None);
    }

    /// Opens `agent`'s details in `window` on `tab`.
    pub(super) fn open(&mut self, window: Option<&str>, agent: &str, tab: Tab) {
        self.in_window(window, |s, tx| {
            crate::dialog::persona_config::scenes::on_tab(
                s,
                agent,
                alfonso_core::panes::persona_config::Tab::Tools,
                tx,
            );
            persona_config::pick_tab(s, tab, tx);
        });
    }

    pub(super) fn close(&mut self, window: Option<&str>) {
        self.in_window(window, crate::dialog::close);
    }

    /// What the pages want of this computer. What they want of a paired one
    /// is tested with its reads.
    pub(super) fn demand(&self) -> Demand {
        Demand {
            there: Default::default(),
            ..Demand::in_sight(&self.rt.state)
        }
    }

    /// One poll's flow reads, as the window's poll makes them: what landed
    /// is taken in, then every window's demand starts what is due.
    pub(super) fn poll(&mut self) {
        let live = &mut self.live;
        self.rt.update(|s, tx| {
            live.take(&mut s.data, &mut s.chat_files);
            let demand = Demand::in_sight(s);
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, demand, now, tx);
        });
    }

    /// Polls a while longer, for anything a poll would wrongly start again.
    pub(super) fn idle(&mut self) {
        for _ in 0..10 {
            self.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Polls until `ready` holds, for at most ten seconds: the reads run on
    /// the connection's own threads.
    pub(super) fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.poll();
            if ready(self) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until every request of `expected` is held, unanswered.
    pub(super) fn until_held(&mut self, expected: &[Request]) {
        self.until(&format!("{expected:?} held"), |reads| {
            let held = reads.replay.held();
            expected.iter().all(|request| held.contains(request))
        });
    }

    pub(super) fn release(&self, (op, params): Request, reply: Reply) {
        self.replay.release(op, &params, reply);
    }

    /// How many times `request` was made.
    pub(super) fn count(&self, request: &Request) -> usize {
        self.replay
            .asked()
            .iter()
            .filter(|asked| *asked == request)
            .count()
    }

    /// The watch lease of the overview for `scope`: above zero while some
    /// window wants it, zero once none does.
    pub(super) fn lease(&self, scope: &Scope) -> i64 {
        self.live
            .flow_reads
            .leases
            .get(scope)
            .map_or(0, |lease| lease.load(Ordering::Relaxed))
    }

    /// The agent id of the persona list held for `agent`.
    pub(super) fn list_of(&self, agent: &str) -> Option<String> {
        match self.rt.state.data.flows.personas.get(agent)? {
            Ok(list) => Some(list.agent_id.clone()),
            Err(failure) => panic!("{agent}'s list failed: {failure:?}"),
        }
    }
}

#[test]
fn made_of_on_flows_reads_its_alfonsos_overview_templates_and_list_once() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let scope = Some(agent.clone());
    reads.hold_here(&agent);
    reads.open(None, &agent, Tab::Flows);
    let demand = reads.demand();
    assert_eq!(demand.overviews, BTreeSet::from([scope.clone()]));
    assert!(demand.templates);
    assert_eq!(demand.personas, BTreeSet::from([agent.clone()]));
    assert_eq!(demand.detail, None, "the page reads no flow in full");

    let expected = [watch(&agent), templates(), list(&agent)];
    reads.until_held(&expected);

    // Answered in the reverse of the order asked: each lands on its own.
    reads.release(list(&agent), list_reply(&agent));
    reads.until("the persona list", |reads| reads.list_of(&agent).is_some());
    assert_eq!(reads.list_of(&agent).as_deref(), Some(agent.as_str()));
    assert!(reads.rt.state.data.flows.templates.is_none());
    assert!(!reads.rt.state.data.flows.lists.contains_key(&scope));
    reads.release(templates(), templates_reply());
    reads.until("the templates", |reads| {
        matches!(reads.rt.state.data.flows.templates, Some(Ok(_)))
    });
    reads.release(watch(&agent), watch_reply());
    reads.until("the overview", |reads| {
        matches!(reads.rt.state.data.flows.lists.get(&scope), Some(Ok(_)))
    });

    reads.idle();
    for request in &expected {
        assert_eq!(reads.count(request), 1, "{request:?} is made once");
    }
    assert_eq!(
        reads.replay.asked().len(),
        expected.len(),
        "while the watch is up nothing else is read: {:?}",
        reads.replay.asked()
    );
    assert!(reads.lease(&scope) > 0, "the overview's watch is wanted");
}

#[test]
fn made_of_reads_flows_only_uncovered_on_the_flows_tab_of_an_existing_alfonso() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    reads.hold_here(&agent);
    let nothing = |reads: &mut Reads, what: &str| {
        reads.idle();
        assert!(reads.demand() == Demand::default(), "{what} wants no flows");
        assert!(reads.replay.asked().is_empty(), "{what} reads no flows");
    };

    let opened = agent.clone();
    reads.in_window(None, |s, tx| crate::dialog::details::open(s, &opened, tx));
    nothing(&mut reads, "the details alone");
    reads.in_window(None, |s, tx| {
        crate::dialog::persona_config::scenes::on_tab(
            s,
            &opened,
            alfonso_core::panes::persona_config::Tab::Tools,
            tx,
        );
    });
    nothing(&mut reads, "Made of on Tools");
    reads.in_window(None, |s, tx| persona_config::pick_tab(s, Tab::Skills, tx));
    nothing(&mut reads, "Made of on Skills");

    reads.in_window(None, |s, tx| persona_config::pick_tab(s, Tab::Flows, tx));
    reads.until_held(&[watch(&agent), templates(), list(&agent)]);
    assert!(reads.lease(&Some(agent.clone())) > 0);

    // Another page over it: its Flows tab is out of sight.
    let before = reads.replay.asked().len();
    reads.in_window(None, |s, tx| {
        let read = persona_config::scenes::sample("fresh");
        let page = persona_config::Opened::preview("Nova", None, read);
        persona_config::cover(s, page, "back", tx);
        persona_config::pick_tab(s, Tab::Flows, tx);
    });
    reads.idle();
    assert!(
        reads.demand() == Demand::default(),
        "a covered page, and a preview's Flows tab, want no flows"
    );
    assert_eq!(reads.lease(&Some(agent.clone())), 0, "the watch is let go");
    assert_eq!(reads.replay.asked().len(), before, "and nothing is read");

    // The hire form's page shows an Alfonso that doesn't exist yet.
    reads.close(None);
    reads.close(None);
    reads.close(None);
    reads.in_window(None, |s, tx| {
        let read = persona_config::scenes::sample("fresh");
        let page = persona_config::Opened::hire("Nova", None, read);
        s.open_dialog(tx.window_key(), Dialog::PersonaConfig(Box::new(page)));
        persona_config::pick_tab(s, Tab::Flows, tx);
    });
    reads.idle();
    assert!(
        reads.demand() == Demand::default(),
        "the hire form wants no flows"
    );
    assert_eq!(reads.replay.asked().len(), before, "and reads nothing");
    reads.close(None);

    // The sample fleet is never read.
    reads.open(None, &agent, Tab::Flows);
    reads.rt.update(|s, _| s.model.source = Source::Sample);
    reads.idle();
    assert!(
        reads.demand() == Demand::default(),
        "the sample wants no flows"
    );
    assert_eq!(reads.replay.asked().len(), before, "and reads nothing");
}

#[test]
fn made_of_reads_nothing_here_for_an_alfonso_this_computer_does_not_hold() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let scope = Some(agent.clone());
    reads.open(None, &agent, Tab::Flows);
    let nothing = |reads: &mut Reads, what: &str, asked: usize| {
        reads.idle();
        assert!(
            reads.demand() == Demand::default(),
            "{what}: no flows wanted"
        );
        assert_eq!(reads.replay.asked().len(), asked, "{what}: nothing read");
        assert_eq!(reads.lease(&scope), 0, "{what}: no watch wanted");
    };

    nothing(&mut reads, "before its binding is decided", 0);
    reads.hold_elsewhere(&agent, false);
    nothing(&mut reads, "waiting for a paired computer's link", 0);
    reads.hold_elsewhere(&agent, true);
    nothing(&mut reads, "read through a paired computer", 0);

    reads.hold_here(&agent);
    let expected = [watch(&agent), templates(), list(&agent)];
    reads.until_held(&expected);
    reads.release(list(&agent), list_reply(&agent));
    reads.release(templates(), templates_reply());
    reads.release(watch(&agent), watch_reply());
    reads.until("every read landed", |reads| {
        reads.list_of(&agent).is_some() && reads.rt.state.data.flows.lists.contains_key(&scope)
    });

    // It moves away: its watch is let go, and nothing more is read here.
    reads.hold_elsewhere(&agent, true);
    nothing(&mut reads, "after moving away", expected.len());

    // It comes back: the page wants its flows again and reads its list
    // and the templates afresh; the watch still open is wanted again.
    reads.hold_here(&agent);
    reads.until_held(&[templates(), list(&agent)]);
    assert!(reads.lease(&scope) > 0);
    reads.idle();
    assert_eq!(reads.count(&list(&agent)), 2);
    assert_eq!(reads.count(&templates()), 2);
}

#[test]
fn windows_share_one_read_per_alfonso_and_closing_one_keeps_the_others() {
    let mut reads = Reads::new();
    let (x, y) = (reads.agent(0), reads.agent(1));
    assert_ne!(x, y);
    reads.hold_here(&x);
    reads.hold_here(&y);
    reads.rt.update(|s, _| s.open_test_window("b"));

    reads.open(None, &x, Tab::Flows);
    reads.open(Some("b"), &y, Tab::Flows);
    let demand = reads.demand();
    assert_eq!(
        demand.overviews,
        BTreeSet::from([Some(x.clone()), Some(y.clone())])
    );
    assert_eq!(demand.personas, BTreeSet::from([x.clone(), y.clone()]));
    let expected = [watch(&x), watch(&y), templates(), list(&x), list(&y)];
    reads.until_held(&expected);

    // Y's list answers before X's, which each window asked first.
    reads.release(list(&y), list_reply(&y));
    reads.until("Y's list", |reads| reads.list_of(&y).is_some());
    assert_eq!(reads.list_of(&x), None, "X's list is still on its way");
    reads.release(list(&x), list_reply(&x));
    reads.until("X's list", |reads| reads.list_of(&x).is_some());
    assert_eq!(reads.list_of(&x).as_deref(), Some(x.as_str()));
    assert_eq!(reads.list_of(&y).as_deref(), Some(y.as_str()));
    reads.release(templates(), templates_reply());
    reads.release(watch(&x), watch_reply());
    reads.release(watch(&y), watch_reply());
    reads.idle();
    for request in &expected {
        assert_eq!(reads.count(request), 1, "{request:?} is made once");
    }

    // The second window turns to X too: the same need, read once already.
    reads.close(Some("b"));
    reads.open(Some("b"), &x, Tab::Flows);
    reads.idle();
    assert_eq!(reads.demand().personas, BTreeSet::from([x.clone()]));
    assert_eq!(reads.lease(&Some(y.clone())), 0, "Y's watch is let go");
    assert!(reads.lease(&Some(x.clone())) > 0);
    assert_eq!(reads.replay.asked().len(), expected.len(), "nothing more");

    // The first window closes its page; the second still shows X's.
    reads.close(None);
    reads.idle();
    assert_eq!(reads.demand().overviews, BTreeSet::from([Some(x.clone())]));
    assert!(reads.lease(&Some(x.clone())) > 0, "X's watch stays wanted");
    assert_eq!(reads.replay.asked().len(), expected.len(), "nothing more");

    reads.close(Some("b"));
    reads.idle();
    assert!(reads.demand() == Demand::default());
    assert_eq!(reads.lease(&Some(x.clone())), 0, "no window wants X's");
}

#[test]
fn made_of_shares_the_flows_place_and_leaves_its_choices_as_they_were() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let owner = "agent_fleet_owner";
    let flow_id = "sample-calendar_61666885b4a4d111";
    reads.hold_here(&agent);
    // The Flows place, with a persona's flow picked, and a Flows pane in
    // the Alfonso's own group beside it.
    let grouped = agent.clone();
    reads.rt.update(|s, _| {
        use alfonso_core::views::{Extent::Fr, Node, row};

        let value = json!({"flows": [{"flow_id": flow_id, "title": "Calendar",
            "state": "enabled", "owner": owner,
            "persona": {"id": "sample-sage", "package": "sample-calendar", "off": false,
                "source_kind": "package"}}], "removed_count": 0});
        s.data.flows.apply_list(None, flows::overview(&value));
        fleet::pick(&mut s.data.flows, flow_id.into());
        s.set_shown_root(row(vec![
            (Node::pane(2, crate::views::Component::Flows), Fr(1.)),
            (Node::pane(3, crate::views::Component::FlowDetails), Fr(1.)),
            (
                Node::Group {
                    id: 4,
                    agent: grouped,
                    root: Box::new(Node::pane(5, crate::views::Component::Flows)),
                },
                Fr(1.),
            ),
        ]));
    });
    let place = |s: &App| {
        let held = &s.data.flows;
        (
            held.scope.clone(),
            held.tab,
            held.filter,
            held.picked.clone(),
            held.picked_template.clone(),
            held.show_removed,
            held.removed.keys().cloned().collect::<BTreeSet<_>>(),
        )
    };
    let before = place(&reads.rt.state);
    let fleet_only = reads.demand();
    assert_eq!(fleet_only.detail.as_deref(), Some(flow_id));
    assert_eq!(fleet_only.personas, BTreeSet::from([owner.to_owned()]));
    assert_eq!(
        fleet_only.overviews,
        BTreeSet::from([None, Some(agent.clone())])
    );
    reads.until_held(&[watch(&agent), list(owner)]);

    // The page over the place wants its Alfonso's list beside the picked
    // flow's persona, which stays the one flow read in full.
    reads.open(None, &agent, Tab::Flows);
    let both = reads.demand();
    assert_eq!(both.detail.as_deref(), Some(flow_id));
    assert_eq!(
        both.personas,
        BTreeSet::from([owner.to_owned(), agent.clone()])
    );
    assert_eq!(both.overviews, fleet_only.overviews, "the group's overview");
    reads.until_held(&[list(&agent)]);
    reads.release(list(owner), list_reply(owner));
    reads.release(list(&agent), list_reply(&agent));
    reads.release(watch(&agent), watch_reply());
    reads.idle();
    assert_eq!(reads.count(&watch(&agent)), 1, "one watch for both");
    assert_eq!(reads.count(&list(owner)), 1);
    assert_eq!(reads.count(&list(&agent)), 1);
    assert_eq!(reads.count(&templates()), 1);

    // Closing the page leaves the group's pane its watch.
    reads.close(None);
    reads.idle();
    assert!(reads.lease(&Some(agent.clone())) > 0);
    assert!(reads.demand() == fleet_only);
    assert!(place(&reads.rt.state) == before, "the place is as it was");
    assert_eq!(reads.count(&list(owner)), 1);
}

#[test]
fn a_refused_watch_for_the_page_falls_back_to_one_read_at_a_time() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    let scope = Some(agent.clone());
    reads.hold_here(&agent);
    reads.open(None, &agent, Tab::Flows);
    reads.until_held(&[watch(&agent)]);
    assert_eq!(reads.count(&overview(&agent)), 0, "the watch reads first");

    // The watch is refused: one plain read takes its place, and polls
    // while it is on its way start no other.
    reads.release(
        watch(&agent),
        Err("Automations doesn’t share flows with this app yet.".into()),
    );
    reads.until_held(&[overview(&agent)]);
    reads.idle();
    assert_eq!(reads.count(&overview(&agent)), 1, "one read at a time");
    reads.release(overview(&agent), overview_reply());
    reads.until("the overview", |reads| {
        matches!(reads.rt.state.data.flows.lists.get(&scope), Some(Ok(_)))
    });
    // The next read waits for the timed reread, which no poll brings on.
    reads.idle();
    assert_eq!(
        reads.count(&overview(&agent)),
        1,
        "no read before it is due"
    );
    assert_eq!(
        reads.count(&watch(&agent)),
        1,
        "no second watch opens: retrying is the open watch's own"
    );
    assert!(reads.lease(&scope) > 0);
}

/* -------------------------------------------------------- first installs */

/// A first install Basal recorded in `fixtures/flows-phone-v1-key-wait`, as
/// `agent`'s copy `id`: `flow_id`, `owner`, the `title` that only repeats
/// the id, and `audience.id` where it names an audience, rewritten.
fn first_install(recorded: &str, agent: &str, id: &str) -> Value {
    let recorded: Value = serde_json::from_str(recorded).unwrap();
    let mut flow = recorded["response"]["result"]["flows"][0].clone();
    assert_eq!(flow["title"], flow["flow_id"], "titled by its id alone");
    flow["flow_id"] = id.into();
    flow["title"] = id.into();
    flow["owner"] = agent.into();
    if flow["audience"].is_object() {
        flow["audience"]["id"] = agent.into();
    }
    flow
}

const WAITING: &str =
    include_str!("../../../fixtures/flows-phone-v1-key-wait/overview-first-waiting.json");
const ENDED: &str =
    include_str!("../../../fixtures/flows-phone-v1-key-wait/overview-first-ended.json");
const RAN_OUT: &str =
    include_str!("../../../fixtures/flows-phone-v1-key-wait/overview-first-deadline.json");
const LOST_VERSION: &str =
    include_str!("../../../fixtures/flows-phone-v1-key-wait/overview-revoked-legacy-module.json");

/// The purpose the recorded first installs state.
const PURPOSE: &str = "Review or install a catalog flow";
/// How a first install that waits for its keys stands, as its row is spoken.
const WAITS_FOR_KEYS: &str = "Waiting for key access.";

/// The first Alfonso's page on Flows, in a window that leaves the page its
/// full height, after its reads answered over their own routes: `flows` as
/// the overview watch's snapshot and `list_of` as its persona flow list,
/// beside the configuration both speak of. Gives the Alfonso's id too.
fn page_of(
    flows: impl FnOnce(&str) -> Vec<Value>,
    list_of: impl FnOnce(&str) -> Value,
) -> (Reads, String) {
    let mut reads = Reads::sized((1200., 1000.));
    let agent = reads.agent(0);
    reads.hold_here(&agent);
    let configuration = alfonso_core::wire::agent_configuration::configuration(
        &serde_json::to_vec(&flow_scenes::configuration_reply()).unwrap(),
    )
    .unwrap();
    let id = agent.clone();
    reads
        .rt
        .update(move |s, _| s.data.configurations.set(&id, Ok(configuration)));
    reads.open(None, &agent, Tab::Flows);
    reads.until_held(&[watch(&agent), templates(), list(&agent)]);
    let mut snapshot: Value = serde_json::from_slice(&watch_reply().unwrap()).unwrap();
    snapshot["body"]["flows"] = flows(&agent).into();
    reads.release(watch(&agent), Ok(serde_json::to_vec(&snapshot).unwrap()));
    reads.release(
        list(&agent),
        Ok(serde_json::to_vec(&list_of(&agent)).unwrap()),
    );
    reads.release(templates(), templates_reply());
    let scope = Some(agent.clone());
    reads.until("the page's reads", |reads| {
        let flows = &reads.rt.state.data.flows;
        matches!(flows.lists.get(&scope), Some(Ok(_)))
            && matches!(flows.templates, Some(Ok(_)))
            && reads.list_of(&agent).is_some()
    });
    settle(&mut reads.rt, 3);
    (reads, agent)
}

/// The one control drawn whose spoken words `named` takes.
fn control(reads: &Reads, what: &str, named: impl Fn(&str) -> bool) -> ElementInfo {
    let mut found = controls(reads, named);
    assert_eq!(found.len(), 1, "{what}: {found:?}");
    found.remove(0)
}

fn controls(reads: &Reads, named: impl Fn(&str) -> bool) -> Vec<ElementInfo> {
    reads
        .rt
        .elements()
        .into_iter()
        .filter(|element| {
            element.focusable && !element.exiting && element.label.as_deref().is_some_and(&named)
        })
        .collect()
}

/// The row spoken as `title` first and `state` last.
fn row_of(reads: &Reads, title: &str, state: &str) -> ElementInfo {
    control(reads, &format!("{title}: {state}"), |label| {
        label.starts_with(&format!("{title}.")) && label.ends_with(&format!(" {state}"))
    })
}

/// Scrolls the tab until the one control whose spoken words `named` takes
/// stands in it, and presses that control.
fn press(reads: &mut Reads, what: &str, named: impl Fn(&str) -> bool) {
    let [x, y, w, h] =
        rect_of(&reads.rt, &persona_config::list_key(Tab::Flows)).expect("the Flows tab");
    let [_, top, _, height] = control(reads, what, &named).rect;
    if top < y || top + height > y + h {
        let delta = y + h / 2. - (top + height / 2.);
        reads.rt.wheel(x + w / 2., y + h / 2., delta);
        settle(&mut reads.rt, 1);
    }
    let rect = control(reads, what, &named).rect;
    click(&mut reads.rt, rect);
    settle(&mut reads.rt, 3);
}

/// Opens the disclosure of the waiting first install.
fn disclose_waiting(reads: &mut Reads) {
    assert_eq!(row_of(reads, PURPOSE, WAITS_FOR_KEYS).expanded, Some(false));
    press(reads, "the waiting first install", |label| {
        label.starts_with(PURPOSE) && label.ends_with(WAITS_FOR_KEYS)
    });
    assert_eq!(row_of(reads, PURPOSE, WAITS_FOR_KEYS).expanded, Some(true));
}

/// Every Turn off and Turn on drawn, by its spoken words.
fn switches(reads: &Reads) -> Vec<String> {
    controls(reads, |label| {
        label.starts_with("Turn off ") || label.starts_with("Turn on ")
    })
    .into_iter()
    .filter_map(|element| element.label)
    .collect()
}

/// Each kind of first install, brought by the page's own overview watch,
/// stands under the heading that says no more of it than Basal does, called
/// by its purpose and saying how it stands. None of them is active.
#[test]
fn made_of_lists_each_first_install_by_how_it_stands() {
    let (reads, agent) = page_of(
        |agent| {
            let install = |recorded: &str, id: &str| first_install(recorded, agent, id);
            let mut unclear = install(WAITING, "first-unclear");
            unclear["waiting_on"] = "weather".into();
            let mut approval = install(WAITING, "first-approval");
            approval.as_object_mut().unwrap().remove("waiting_on");
            vec![
                install(WAITING, "first-waiting"),
                install(ENDED, "first-ended"),
                install(RAN_OUT, "first-ran-out"),
                unclear,
                install(LOST_VERSION, "lost-version"),
                approval,
            ]
        },
        // With nothing under Off, every row below is drawn without
        // scrolling.
        |agent| {
            let mut list = flow_scenes::list_reply(agent);
            let declared = list["result"]["flows"].as_array_mut().unwrap();
            declared.retain(|row| row["off"] == false);
            list
        },
    );
    let name = reads.rt.state.agent(&agent).unwrap().name.clone();
    let heading = |title: String| {
        control(&reads, &title, |label| {
            label == title || label.starts_with(&format!("{title}, "))
        })
        .rect[1]
    };
    let active = heading(format!("Active for {name}, 0"));
    let approval = heading("Waiting for approval, 1".into());
    let attention = heading("Needs attention, 5".into());

    let waits = row_of(&reads, PURPOSE, "Waiting for approval.").rect[1];
    assert!(active < approval && approval < waits && waits < attention);
    for (title, state) in [
        (PURPOSE, WAITS_FOR_KEYS),
        (
            PURPOSE,
            "Not installed. Access to a required key ended or was refused.",
        ),
        (
            PURPOSE,
            "Not installed. The time to get key access ran out.",
        ),
        (PURPOSE, "Needs attention."),
        // A stored copy keeps the title it has.
        ("lost-version", "Needs attention."),
    ] {
        let row = row_of(&reads, title, state);
        assert!(
            attention < row.rect[1],
            "{state} stands under Needs attention"
        );
        let label = row.label.unwrap();
        assert!(!label.contains("first-"), "no id is said: {label}");
        assert_eq!(label.matches(title).count(), 1, "said once: {label}");
    }
}

/// The board tidy's first install waits for keys, and its persona list
/// declares it. Its own disclosure offers no Turn off or Turn on, whether
/// the persona has it on or off; another copy keeps its Turn off; and a kind
/// turned off turns on from its own row under Off.
#[test]
fn a_waiting_first_install_carries_no_switch_and_leaves_the_others_theirs() {
    for off in [false, true] {
        let (mut reads, _) = page_of(
            |agent| {
                let mut flows = flow_scenes::copies_flows(agent, 0);
                let board = flows
                    .iter_mut()
                    .find(|flow| flow["flow_id"] == flow_scenes::BOARD_COPY)
                    .unwrap();
                let keeper = board["managed_by"].take();
                *board = first_install(WAITING, agent, flow_scenes::BOARD_COPY);
                board["managed_by"] = keeper;
                flows
            },
            |agent| {
                let mut list = flow_scenes::list_reply(agent);
                let board = list["result"]["flows"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|row| row["package"] == "board-tidy")
                    .unwrap();
                board["off"] = off.into();
                board["can_turn_off"] = (!off).into();
                board["can_turn_on"] = off.into();
                board["state"] = if off { "off" } else { "on" }.into();
                list
            },
        );
        let attention = control(&reads, "Needs attention", |label| {
            label.starts_with("Needs attention, ")
        });
        let row = row_of(&reads, PURPOSE, WAITS_FOR_KEYS);
        assert!(row.rect[1] > attention.rect[1], "off: {off}");

        assert_eq!(
            switches(&reads).contains(&"Turn on board-tidy".to_owned()),
            off,
            "the kind turned off has its own Turn on: {:?}",
            switches(&reads)
        );
        disclose_waiting(&mut reads);
        assert!(labelled(&reads.rt, "Open in Automations").is_some());
        assert!(
            switches(&reads)
                .iter()
                .all(|label| !label.contains(PURPOSE)),
            "off: {off}: {:?}",
            switches(&reads)
        );

        press(&mut reads, "the docs copy", |label| {
            label.starts_with("Review docs proposals.")
        });
        assert!(
            switches(&reads).contains(&"Turn off Review docs proposals".to_owned()),
            "another copy keeps its own, off: {off}: {:?}",
            switches(&reads)
        );
    }
}

/// The link from a first install's disclosure closes the page and picks the
/// install in the Flows place. The place shows what the overview says and
/// sends no request for the flow's details: Basal stores no flow yet to give
/// any for.
#[test]
fn a_waiting_first_install_opens_in_flows_and_reads_no_details() {
    const ID: &str = "first-waiting";
    let (mut reads, _) = page_of(
        |agent| vec![first_install(WAITING, agent, ID)],
        flow_scenes::list_reply,
    );
    disclose_waiting(&mut reads);
    press(&mut reads, "the link", |label| {
        label == "Open in Automations"
    });
    let s = &reads.rt.state;
    assert!(s.windows.first().dialog.is_none(), "the page closed");
    assert_eq!(s.data.flows.picked.as_deref(), Some(ID));
    let shown = s.shown_panes(crate::state::FIRST);
    assert!(
        shown
            .iter()
            .any(|(_, pane)| *pane == crate::views::Component::Flows)
    );
    reads.idle();
    let details = reads
        .replay
        .asked()
        .iter()
        .filter(|(op, _)| *op == Op::BasalFlowDetails)
        .count();
    assert_eq!(details, 0, "nothing is stored to read in full");
}
