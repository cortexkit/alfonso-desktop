//! How the persona flow list a "What it is made of" page reads stays to
//! the binding and persona its Alfonso has now, and how Turn off and Turn
//! on writes, and the reads of the list each begins, settle whatever order
//! their answers land in. Every request goes to a stand-in that holds it
//! until the test answers it.

use alfonso_core::panes::persona_config::Tab;
use alfonso_core::wire::Op;
use alfonso_core::wire::flows::PersonaWrite;
use alfonso_core::wire::persona_flows::{List, Override, State};
use serde_json::{Value, json};

use super::Demand;
use super::made_of_tests::{
    Reads, Reply, Request, list, list_reply, templates, templates_reply, watch, watch_reply,
};
use crate::dialog::persona_config;

const CALENDAR: &str = "sample-calendar";
const CLEANUP: &str = "sample-cleanup";
const UNANSWERED: &str = "Agent Coordination didn\u{2019}t answer in time.";

/// One of Agent Coordination's recorded persona flow lists
/// (`fixtures/persona-flows-v1/`) as its route answers it, with one field
/// rewritten: `result.agent_id` names `agent`, so the list is that
/// Alfonso's.
fn recorded(name: &str, agent: &str) -> Reply {
    let bytes: &[u8] = match name {
        "after-disable" => {
            include_bytes!("../../../fixtures/persona-flows-v1/list-after-disable.json")
        }
        "after-clear" => include_bytes!("../../../fixtures/persona-flows-v1/list-after-clear.json"),
        other => panic!("no list {other}"),
    };
    let vector: Value = serde_json::from_slice(bytes).unwrap();
    let mut reply = vector["reply"].clone();
    reply["result"]["agent_id"] = agent.into();
    Ok(serde_json::to_vec(&reply).unwrap())
}

/// The recorded `list.json` as [`list_reply`] gives it, with every pending
/// declaration also left out: a list that waits for no flow to show.
fn settled(agent: &str) -> Reply {
    let mut reply: Value = serde_json::from_slice(&list_reply(agent).unwrap()).unwrap();
    let rows = reply["result"]["flows"].as_array_mut().unwrap();
    rows.retain(|row| row["state"] != "pending");
    Ok(serde_json::to_vec(&reply).unwrap())
}

/// Agent Coordination's recorded answer to a Turn off (`disabled`) or a
/// Turn on (`fixtures/persona-flows-v1/override-*.json`), with
/// `result.agent` and `result.package` rewritten to name `agent` and
/// `package`, as an answer to that write does.
fn receipt(agent: &str, package: &str, disabled: bool) -> Reply {
    let bytes: &[u8] = if disabled {
        include_bytes!("../../../fixtures/persona-flows-v1/override-disable.json")
    } else {
        include_bytes!("../../../fixtures/persona-flows-v1/override-clear.json")
    };
    let vector: Value = serde_json::from_slice(bytes).unwrap();
    let mut reply = vector["reply"].clone();
    reply["result"]["agent"] = agent.into();
    reply["result"]["package"] = package.into();
    Ok(serde_json::to_vec(&reply).unwrap())
}

fn turn_off(agent: &str, package: &str) -> Request {
    (
        Op::CorePersonaFlowsOverride,
        json!({"agent": agent, "package": package, "disabled": true}),
    )
}

fn turn_on(agent: &str, package: &str) -> Request {
    (
        Op::CorePersonaFlowsOverride,
        json!({"agent": agent, "package": package, "clear": true}),
    )
}

impl Reads {
    /// Opens the sample fleet's first Alfonso's page on Flows, read here,
    /// and answers its first reads: the recorded list, templates and
    /// overview. Gives the Alfonso's id.
    fn entered(&mut self) -> String {
        let agent = self.agent(0);
        self.hold_here(&agent);
        self.open(None, &agent, Tab::Flows);
        self.until_held(&[watch(&agent), templates(), list(&agent)]);
        self.release(list(&agent), list_reply(&agent));
        self.release(templates(), templates_reply());
        self.release(watch(&agent), watch_reply());
        let scope = Some(agent.clone());
        self.until("the page's first reads", |reads| {
            reads.list_of(&agent).is_some()
                && matches!(reads.rt.state.data.flows.lists.get(&scope), Some(Ok(_)))
        });
        agent
    }

    /// Turns `package` off for `agent`, or back on when `clear`, as an
    /// admitted press does.
    fn switch(&mut self, agent: &str, package: &str, clear: bool) {
        let request = Override {
            agent: agent.into(),
            package: package.into(),
            clear,
        };
        let live = &self.live;
        self.rt.update(|s, _| {
            let call = live.flow_link().expect("the stand-in");
            live.switch_persona_flow(&mut s.data, request, call);
        });
    }

    fn write_of(&self, agent: &str, package: &str) -> Option<PersonaWrite> {
        let key = (agent.to_owned(), package.to_owned());
        self.rt.state.data.flows.persona_writes.get(&key).cloned()
    }

    fn failed(&self, agent: &str) -> bool {
        self.rt
            .state
            .data
            .flows
            .persona_held(agent)
            .failed
            .is_some()
    }

    fn current(&self, agent: &str) -> bool {
        self.rt.state.data.flows.persona_held(agent).current
    }

    /// The list held for `agent`, or kept beside a failure.
    fn shown_list(&self, agent: &str) -> Option<List> {
        self.rt.state.data.flows.persona_held(agent).list.cloned()
    }

    /// One poll, while a page in sight keeps a mark for a flow it turned
    /// on for `agent` that has yet to show.
    fn poll_marked(&mut self, agent: &str) {
        let live = &mut self.live;
        self.rt.update(|s, tx| {
            live.take(&mut s.data, &mut s.chat_files);
            let mut demand = Demand::in_sight(s);
            demand.marked.insert(agent.to_owned());
            let now = crate::shared_clock::now(s, tx);
            live.read_flows(&mut s.data, demand, now, tx);
        });
    }
}

/// Whether `list` says `package` is off.
fn off(list: &List, package: &str) -> bool {
    list.flows
        .iter()
        .any(|row| row.package == package && row.off && row.state == State::Off)
}

/// Two admitted switches on different packages of one Alfonso, each
/// answered: Calendar turned off, then Cleanup turned on. Each answer began
/// a read of the list, both still held: Calendar's, begun between the two
/// answers, and Cleanup's, begun after both.
fn two_switches() -> (Reads, String) {
    let mut reads = Reads::new();
    let agent = reads.entered();
    reads.switch(&agent, CALENDAR, false);
    reads.switch(&agent, CLEANUP, true);
    reads.until_held(&[turn_off(&agent, CALENDAR), turn_on(&agent, CLEANUP)]);
    assert_eq!(
        reads.write_of(&agent, CALENDAR),
        Some(PersonaWrite::Sending)
    );
    assert_eq!(reads.write_of(&agent, CLEANUP), Some(PersonaWrite::Sending));
    // Pressed again while on its way, nothing more is sent.
    reads.switch(&agent, CALENDAR, false);
    reads.idle();
    assert_eq!(reads.count(&turn_off(&agent, CALENDAR)), 1);

    reads.release(turn_off(&agent, CALENDAR), receipt(&agent, CALENDAR, true));
    reads.until("Calendar's answer and its reread", |reads| {
        reads.write_of(&agent, CALENDAR) == Some(PersonaWrite::Rereading)
            && reads.count(&list(&agent)) == 2
    });
    reads.release(turn_on(&agent, CLEANUP), receipt(&agent, CLEANUP, false));
    reads.until("Cleanup's answer and its reread", |reads| {
        reads.write_of(&agent, CLEANUP) == Some(PersonaWrite::Rereading)
            && reads.count(&list(&agent)) == 3
    });
    assert_eq!(reads.replay.held(), [list(&agent), list(&agent)]);
    (reads, agent)
}

#[test]
fn a_later_reread_confirming_both_switches_outlasts_the_earlier_ones_late_failure() {
    let (mut reads, agent) = two_switches();
    reads.replay.release_latest(
        list(&agent).0,
        &list(&agent).1,
        recorded("after-disable", &agent),
    );
    reads.until("both switches confirmed", |reads| {
        reads.write_of(&agent, CALENDAR).is_none() && reads.write_of(&agent, CLEANUP).is_none()
    });
    reads.release(list(&agent), Err(UNANSWERED.into()));
    reads.idle();
    for package in [CALENDAR, CLEANUP] {
        assert_eq!(
            reads.write_of(&agent, package),
            None,
            "{package}: neither busy nor refused"
        );
        assert!(
            reads
                .rt
                .state
                .data
                .flows
                .persona_switch_open(&agent, package)
        );
    }
    assert!(
        !reads.failed(&agent),
        "the earlier read's failure is older than the list"
    );
    assert!(reads.current(&agent));
    assert!(off(&reads.shown_list(&agent).unwrap(), CALENDAR));
}

#[test]
fn when_only_the_later_reread_fails_its_switch_waits_for_a_later_list_in_either_order() {
    for later_first in [false, true] {
        let (mut reads, agent) = two_switches();
        let (op, params) = list(&agent);
        if later_first {
            reads
                .replay
                .release_latest(op, &params, Err(UNANSWERED.into()));
            reads.until("the later reread's failure", |reads| reads.failed(&agent));
            reads.release(list(&agent), recorded("after-disable", &agent));
        } else {
            reads.release(list(&agent), recorded("after-disable", &agent));
            reads.until("the earlier reread", |reads| {
                reads.write_of(&agent, CALENDAR).is_none()
            });
            reads.release(list(&agent), Err(UNANSWERED.into()));
        }
        reads.until("both rereads", |reads| {
            reads.failed(&agent) && reads.write_of(&agent, CALENDAR).is_none()
        });
        assert_eq!(
            reads.write_of(&agent, CLEANUP),
            Some(PersonaWrite::Rereading),
            "{later_first}: the earlier list cannot confirm Cleanup, and its failed reread is no refusal"
        );
        assert!(!reads.current(&agent), "{later_first}");
        let kept = reads.shown_list(&agent).expect("the last good list");
        assert!(off(&kept, CALENDAR), "{later_first}: the newest good list");

        // No second Turn on is sent before a list begun after it answers.
        reads.switch(&agent, CLEANUP, true);
        reads.idle();
        assert_eq!(reads.count(&turn_on(&agent, CLEANUP)), 1, "{later_first}");

        // The page comes into sight again and reads the list afresh.
        reads.in_window(None, |s, tx| persona_config::pick_tab(s, Tab::Skills, tx));
        reads.idle();
        reads.in_window(None, |s, tx| persona_config::pick_tab(s, Tab::Flows, tx));
        reads.until_held(&[list(&agent)]);
        reads.release(list(&agent), recorded("after-clear", &agent));
        reads.until("a later list", |reads| {
            reads.write_of(&agent, CLEANUP).is_none()
        });
        assert!(!reads.failed(&agent), "{later_first}");
        assert!(reads.current(&agent), "{later_first}");
        assert!(
            reads
                .rt
                .state
                .data
                .flows
                .persona_switch_open(&agent, CLEANUP)
        );
    }
}

#[test]
fn a_list_read_for_an_earlier_binding_never_shows_for_the_new_one() {
    let mut reads = Reads::new();
    let agent = reads.agent(0);
    reads.hold_here(&agent);
    reads.open(None, &agent, Tab::Flows);
    reads.until_held(&[list(&agent)]);
    let first = reads.rt.state.data.binding_number(&agent);

    reads.hold_elsewhere(&agent, true);
    reads.idle();
    reads.hold_here(&agent);
    let second = reads.rt.state.data.binding_number(&agent);
    assert!(first.is_some() && second.is_some() && first != second);
    reads.until("a read for the new binding", |reads| {
        reads.count(&list(&agent)) == 2
    });
    // The earlier binding's read answers first, then the new one's.
    reads.release(list(&agent), list_reply(&agent));
    reads.idle();
    assert_eq!(
        reads.shown_list(&agent),
        None,
        "nothing read before the move"
    );
    reads.release(list(&agent), recorded("after-disable", &agent));
    reads.until("the new binding's list", |reads| {
        reads.shown_list(&agent).is_some()
    });
    assert!(off(&reads.shown_list(&agent).unwrap(), CALENDAR));
    assert!(reads.current(&agent));
}

#[test]
fn a_new_revision_or_persona_rereads_the_list_and_drops_what_the_old_persona_gave() {
    let mut reads = Reads::new();
    let agent = reads.entered();
    let persona = persona_config::scenes::sample("fresh").persona.id;
    let configure = |reads: &mut Reads, persona: &str, revision: u64| {
        let mut read = persona_config::scenes::sample("fresh");
        read.persona.id = persona.into();
        read.revision = Some(revision);
        let agent = agent.clone();
        reads
            .rt
            .update(move |s, _| s.data.configurations.set(&agent, Ok(read)));
    };

    configure(&mut reads, &persona, 1);
    reads.idle();
    assert_eq!(
        reads.count(&list(&agent)),
        1,
        "the first configuration read"
    );
    assert!(reads.current(&agent));

    configure(&mut reads, &persona, 2);
    reads.until_held(&[list(&agent)]);
    assert_eq!(reads.count(&list(&agent)), 2);
    assert!(reads.shown_list(&agent).is_some(), "the list still shows");
    assert!(
        !reads.current(&agent),
        "but gives no switch until a later read"
    );

    // The persona changes while that read is on its way: what the old
    // one gave goes at once, and its answer is dropped.
    configure(&mut reads, "another-persona", 3);
    reads.until("a read for the new persona", |reads| {
        reads.count(&list(&agent)) == 3
    });
    assert_eq!(reads.shown_list(&agent), None);
    reads.release(list(&agent), list_reply(&agent));
    reads.idle();
    assert_eq!(reads.shown_list(&agent), None, "the old persona's answer");
    reads.release(list(&agent), recorded("after-clear", &agent));
    reads.until("the new persona's list", |reads| reads.current(&agent));
    reads.idle();
    assert_eq!(
        reads.count(&list(&agent)),
        3,
        "nothing read again meanwhile"
    );
}

#[test]
fn an_overview_change_rereads_the_list_only_while_it_waits_for_a_flow_to_show() {
    let mut reads = Reads::new();
    let agent = reads.entered();
    let scope = Some(agent.clone());
    // The recorded list holds pending declarations.
    let change = |reads: &mut Reads, flows_change: bool| {
        let scope = scope.clone();
        reads.rt.update(move |s, _| {
            let Some(Ok(mut overview)) = s.data.flows.lists.get(&scope).cloned() else {
                panic!("the overview is held");
            };
            overview.as_of += 1;
            if flows_change {
                overview.flows.pop().expect("a flow to drop");
            }
            s.data.flows.apply_list(scope, Ok((overview, Vec::new())));
        });
    };

    change(&mut reads, false);
    reads.idle();
    assert_eq!(reads.count(&list(&agent)), 1, "a renewal reads nothing");
    change(&mut reads, true);
    reads.until_held(&[list(&agent)]);
    reads.release(list(&agent), settled(&agent));
    reads.until("the list that waits for nothing", |reads| {
        reads.replay.held().is_empty()
            && reads
                .shown_list(&agent)
                .is_some_and(|list| list.flows.iter().all(|row| row.state != State::Pending))
    });
    assert_eq!(reads.count(&list(&agent)), 2);

    change(&mut reads, true);
    reads.idle();
    assert_eq!(reads.count(&list(&agent)), 2, "no flow is awaited");
    reads.poll_marked(&agent);
    reads.until("a read for the marked flow", |reads| {
        reads.count(&list(&agent)) == 3
    });
    reads.release(list(&agent), settled(&agent));
    reads.idle();
    assert_eq!(reads.count(&list(&agent)), 3, "read once");
}
