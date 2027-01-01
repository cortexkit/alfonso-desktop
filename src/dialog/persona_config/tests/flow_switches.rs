//! The Flows tab's Turn off and Turn on, and its link to the Flows place,
//! in a window over the copies the scenes hold ([`flow_scenes`]): a press
//! sends exactly the override the switch shows, once, through the input
//! gate; the declaration's every copy shows how it went; a press drawn
//! before something it showed changed sends nothing; and the link leaves
//! for the Flows place only while the page holds nothing unsaved.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Operation;
use alfonso_core::panes::details_dialog::flows::{SWITCH_REFUSED, persona_failure};
use alfonso_core::panes::persona_config::copies::{Host, RETURNING, SwitchState};
use alfonso_core::panes::persona_config::{Item, Tab};
use alfonso_core::views::Component;
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::Refused;
use rune::accesskit::Role;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::flows::{drawn, entries, flows_window};
use super::*;
use crate::dialog::details::tests::Calls;
use crate::dialog::persona_config::flow_scenes::{self, BOARD_COPY};
use crate::dialog::persona_config::flows::{
    self as tab, Entry, OPEN_IN_FLOWS, Part, SAVE_FIRST, Toggle, copy_key, declared_key, open_key,
    press_key, switch_key,
};
use crate::shown::Shown;

mod catalog;

const BOARD: &str = "board-tidy";
const CLEANUP: &str = "sample-cleanup";
/// A second copy the persona keeps of the board tidy, in the tests that
/// need one.
const SECOND_BOARD: &str = "board-tidy_second-copy";

/// How the stand-in for Prefrontal answers a Turn off or Turn on.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// Never: the write stays on its way.
    Never,
    Accept,
    Refuse,
    Lost,
}

/// The stand-in for Prefrontal: how it answers a switch, and the persona
/// list it answers a read with, or none for a read that fails.
struct Prefrontal {
    answer: Answer,
    list: Option<Value>,
}

type Stand = Rc<RefCell<Prefrontal>>;

/// A recorded refusal of an override, as Prefrontal sends it.
fn refusal() -> subc_client_rs::CallError {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/persona-flows-v1/refused-unauthorized-override.json"
    ))
    .unwrap();
    subc_client_rs::CallError::Module(serde_json::from_value(sample["reply"].clone()).unwrap())
}

/// Prefrontal's recorded receipt for the override `params` asked for,
/// naming its Alfonso and package.
fn receipt(params: &Value) -> Vec<u8> {
    let sample: Value = serde_json::from_str(if params["clear"] == true {
        include_str!("../../../../fixtures/persona-flows-v1/override-clear.json")
    } else {
        include_str!("../../../../fixtures/persona-flows-v1/override-disable.json")
    })
    .unwrap();
    let mut reply = sample["reply"].clone();
    reply["result"]["agent"] = params["agent"].clone();
    reply["result"]["package"] = params["package"].clone();
    serde_json::to_vec(&reply).unwrap()
}

/// The scenes' persona list for `agent`, each declaration changed by
/// `change`.
fn list_with(agent: &str, change: impl Fn(&mut Value)) -> Value {
    let mut list = flow_scenes::list_reply(agent);
    for row in list["result"]["flows"].as_array_mut().unwrap() {
        change(row);
    }
    list
}

/// Holds `overview` and `list` for `agent` as the answers to reads begun
/// now.
fn hold(s: &mut App, agent: &str, flows: Vec<Value>, list: &Value) {
    let (overview, _) =
        alfonso_core::wire::flows::overview(&flow_scenes::overview_reply(flows)["result"])
            .expect("the composite overview reads");
    let list = alfonso_core::wire::persona_flows::list_reply(&serde_json::to_vec(list).unwrap())
        .expect("the composite list reads");
    Shown::apply(&mut s.data.flows, |held| {
        held.lists.insert(Some(agent.to_owned()), Ok(overview));
        if let Some(read) = held.begin_persona(agent) {
            held.apply_persona(agent.to_owned(), read, Ok(list));
        }
        true
    });
}

/// The scenes' persona list for `agent`, naming a second board tidy beside
/// the first.
fn board_twice_list(agent: &str) -> Value {
    list_with(agent, |row| {
        if row["package"] == BOARD {
            row["flow_ids"] = json!([BOARD_COPY, SECOND_BOARD]);
        }
    })
}

/// The scenes' copies with a second board tidy after them, which the list
/// names beside the first.
fn hold_board_twice(s: &mut App, agent: &str) {
    let mut flows = flow_scenes::copies_flows(agent, 0);
    let mut second = flows
        .iter()
        .find(|flow| flow["flow_id"] == BOARD_COPY)
        .expect("the board copy")
        .clone();
    second["flow_id"] = json!(SECOND_BOARD);
    flows.push(second);
    hold(s, agent, flows, &board_twice_list(agent));
}

/// The page on its Flows tab over the scenes' copies, with Prefrontal's
/// switch and list writes answered by the stand-in, which answers a list
/// read with the scenes' list until a test changes it. Returns the writes.
fn switch_window(answer: Answer) -> (Runtime<App>, String, Calls, Stand) {
    let (mut rt, id) = flows_window(0);
    // Read through this computer, as the poll decides it: only such an
    // Alfonso's switch is sent from the tab.
    let agent = id.clone();
    rt.update(move |s, _| s.data.decide_for_test(&agent));
    settle(&mut rt, 2);
    assert!(rt.state.data.binding_number(&id).is_some());
    let stand = Rc::new(RefCell::new(Prefrontal {
        answer,
        list: Some(flow_scenes::list_reply(&id)),
    }));
    let writes = Calls::default();
    let (written, answers) = (writes.clone(), stand.clone());
    rt.update(move |s, _| {
        s.place_write_calls = Some(Box::new(move |op, params| {
            written.borrow_mut().push((op, params.clone()));
            let stand = answers.borrow();
            match op {
                Op::CorePersonaFlowsOverride => match stand.answer {
                    Answer::Never => None,
                    Answer::Accept => Some(Ok(receipt(&params))),
                    Answer::Refuse => Some(Err(refusal())),
                    Answer::Lost => Some(Err(subc_client_rs::CallError::OutcomeUnknown(
                        std::io::Error::other("the reply was lost").into(),
                    ))),
                },
                Op::CorePersonaFlowsList => Some(match &stand.list {
                    Some(list) => Ok(list.to_string().into_bytes()),
                    None => Err(refusal()),
                }),
                other => panic!("unexpected write {other:?} {params}"),
            }
        }));
    });
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, id, writes, stand)
}

/// Opens the disclosure of the copy `id` and waits for it.
fn open_copy(rt: &mut Runtime<App>, id: &str) {
    let id = id.to_owned();
    let facts = tab::facts_key(&id);
    rt.update(move |s, tx| tab::turn_copy(s, &id, tx));
    wait_for(rt, "the copy's disclosure", |rt| {
        entries(rt).iter().any(|entry| entry.key == facts)
    });
}

/// The switch the list draws now at `host`.
fn toggle_at(rt: &Runtime<App>, host: &Host) -> Option<Toggle> {
    entries(rt)
        .iter()
        .filter_map(Entry::toggle)
        .find(|toggle| toggle.switch.host == *host)
        .cloned()
}

/// Brings the list's item keyed `item` into the tab's view.
fn bring(rt: &mut Runtime<App>, item: &str) {
    let to = item.to_owned();
    rt.update(move |_, tx| tx.scroll_into_view_in(list_key(Tab::Flows), to));
    settle(rt, 3);
}

/// Brings the list's item keyed `item` into view and presses its control
/// keyed `key`.
fn press_in(rt: &mut Runtime<App>, item: &str, key: &str) {
    bring(rt, item);
    press(rt, key);
}

/// Presses the board copy's switch, in its open disclosure.
fn press_board(rt: &mut Runtime<App>) {
    press_in(
        rt,
        &tab::facts_key(BOARD_COPY),
        &switch_key(&Host::Copy(BOARD_COPY.into())),
    );
}

/// What the disclosure of the copy `id` says of its declaration's switch.
fn outcome_of(rt: &mut Runtime<App>, id: &str) -> Option<String> {
    bring(rt, &tab::facts_key(id));
    drawn(rt, &tab::outcome_key(&copy_key(id))).and_then(|line| line.text)
}

/// Delivers a press of `drawn`, kept from an earlier draw, now.
fn deliver(rt: &mut Runtime<App>, drawn: Toggle) {
    rt.update(move |s, tx| tab::press_switch(s, &drawn, tx));
    settle(rt, 2);
}

/// The words a copy's row is called by now.
fn row_label(rt: &mut Runtime<App>, id: &str) -> String {
    bring(rt, &copy_key(id));
    drawn(rt, &press_key(&copy_key(id)))
        .and_then(|row| row.label)
        .unwrap_or_else(|| panic!("the row of {id} is drawn"))
}

/// The title the board copy's switch names.
fn board_title(rt: &Runtime<App>) -> String {
    entries(rt)
        .into_iter()
        .find_map(|entry| match entry.part {
            Part::Copy(copy) if copy.id == BOARD_COPY => Some(copy.words.title),
            _ => None,
        })
        .expect("the board copy is listed")
}

/// Turn off in the board copy's disclosure sends Prefrontal's disable for
/// exactly that Alfonso and package once, after the gate let the press
/// through for that choice, then reads the list. The page's draft, which
/// only the checks and Save change, is untouched.
#[test]
fn turn_off_in_a_copys_disclosure_sends_the_gated_override_once() {
    let (mut rt, id, writes, stand) = switch_window(Answer::Accept);
    stand.borrow_mut().list = Some(list_with(&id, |row| {
        if row["package"] == BOARD {
            row["off"] = json!(true);
            row["can_turn_off"] = json!(false);
            row["can_turn_on"] = json!(true);
            row["state"] = json!("off");
        }
    }));
    open_copy(&mut rt, BOARD_COPY);
    let key = switch_key(&Host::Copy(BOARD_COPY.into()));
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    let switch = drawn(&rt, &key).expect("the board copy carries Turn off");
    assert_eq!(
        switch.label.as_deref(),
        Some(format!("Turn off {}", board_title(&rt)).as_str())
    );
    assert!(switch.focusable, "a pressable switch takes the keyboard");
    press_board(&mut rt);
    assert_eq!(
        *writes.borrow(),
        [
            (
                Op::CorePersonaFlowsOverride,
                json!({"agent": id, "package": BOARD, "disabled": true})
            ),
            (Op::CorePersonaFlowsList, json!({"agent": id})),
        ],
        "one admitted press sends the shown override, then its reread"
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::persona_flow(&id, BOARD, false)]
    );
    let page = opened(&rt.state, crate::state::FIRST).expect("the page stays open");
    assert!(
        page.draft.as_ref().unwrap().changes().is_empty(),
        "a switch is no edit of the draft"
    );
    assert!(!holds_changes(&rt.state, page), "nothing waits for Save");
}

#[test]
fn waiting_controls_automations_switch() {
    use crate::test_support::waiting::observe;

    for lost in [false, true] {
        let (mut rt, id, calls, stand) =
            switch_window(if lost { Answer::Lost } else { Answer::Accept });
        let agent = id.clone();
        rt.update(move |s, _| hold_board_twice(s, &agent));
        stand.borrow_mut().list = Some(board_twice_list(&id));
        open_copy(&mut rt, BOARD_COPY);
        open_copy(&mut rt, SECOND_BOARD);
        let host = Host::Copy(BOARD_COPY.into());
        let key = switch_key(&host);
        bring(&mut rt, &tab::facts_key(BOARD_COPY));
        rt.update(|s, tx| {
            s.gate_clock += 1.;
            s.held_persona_override = Some(None);
            crate::ui::focus(tx, &key);
        });
        settle(&mut rt, 3);
        let before = calls.borrow().len();
        let seen = observe(
            &mut rt,
            &key,
            |_| calls.borrow().len() == before + 1,
            |rt| rt.update(|s, _| s.held_persona_override.take().flatten().unwrap()(s)),
            |rt| {
                calls.borrow().len() == before + 2
                    && drawn(rt, &key).is_some_and(|button| !button.disabled)
            },
        );
        let moved = seen.while_waiting_at(&[&key, &tab::outcome_key(&copy_key(SECOND_BOARD))]);
        assert!(moved.is_empty(), "lost={lost}: {moved:?}");
        assert!(
            seen.waits_with_focus(),
            "lost={lost}: {:?}",
            seen.focus_problem()
        );
        assert_eq!(calls.borrow()[before].0, Op::CorePersonaFlowsOverride);
        assert_eq!(calls.borrow()[before + 1].0, Op::CorePersonaFlowsList);
    }
}

/// The switch carries the waiting feedback without moving the disclosures
/// of its other copies; a refusal of the write itself
/// shows on every copy, and the switch may be pressed again; a list that
/// couldn't be read after an accepted write shows the details' words on
/// every copy, never a refusal, and the switch waits for a list.
#[test]
fn busy_refusal_and_a_failed_reread_show_on_every_copy_of_the_declaration() {
    let name = |rt: &Runtime<App>, id: &str| rt.state.agent(id).unwrap().name.clone();
    let host = Host::Copy(BOARD_COPY.into());
    let key = switch_key(&host);
    let ready = |rt: &mut Runtime<App>, id: &str| {
        let agent = id.to_owned();
        rt.update(move |s, _| hold_board_twice(s, &agent));
        open_copy(rt, BOARD_COPY);
        open_copy(rt, SECOND_BOARD);
        assert!(
            toggle_at(rt, &Host::Copy(SECOND_BOARD.into())).is_none(),
            "one switch for the declaration"
        );
    };

    let (mut rt, id, writes, _) = switch_window(Answer::Never);
    ready(&mut rt, &id);
    press_board(&mut rt);
    assert_eq!(writes.borrow().len(), 1, "the override went once");
    wait_for(&mut rt, "the busy switch", |rt| {
        toggle_at(rt, &host).is_some_and(|toggle| toggle.switch.state == SwitchState::Sending)
    });
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    let switch = drawn(&rt, &key).expect("the switch stays");
    assert!(
        switch.disabled && switch.focusable,
        "greyed but still a focus stop"
    );
    assert_eq!(
        outcome_of(&mut rt, BOARD_COPY),
        None,
        "the greyed switch says it"
    );
    assert_eq!(
        outcome_of(&mut rt, SECOND_BOARD).as_deref(),
        None,
        "no new line makes the other copy jump"
    );
    rt.update(|s, _| s.gate_clock += 1.);
    let busy = toggle_at(&rt, &host).unwrap();
    deliver(&mut rt, busy);
    assert_eq!(writes.borrow().len(), 1, "no second write while busy");

    let (mut rt, id, writes, stand) = switch_window(Answer::Refuse);
    // The list read after the refusal still names both copies.
    stand.borrow_mut().list = Some(board_twice_list(&id));
    ready(&mut rt, &id);
    press_board(&mut rt);
    wait_for(&mut rt, "the refusal", |rt| {
        toggle_at(rt, &host).is_some_and(|toggle| toggle.switch.state == SwitchState::Refused)
    });
    for copy in [BOARD_COPY, SECOND_BOARD] {
        assert_eq!(
            outcome_of(&mut rt, copy).as_deref(),
            Some(SWITCH_REFUSED),
            "{copy} shows the refusal"
        );
        assert!(row_label(&mut rt, copy).ends_with(SWITCH_REFUSED), "{copy}");
    }
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    assert!(
        drawn(&rt, &key).is_some_and(|switch| !switch.disabled),
        "a refused switch may be pressed again"
    );
    assert_eq!(writes.borrow().len(), 2, "the override and its reread");

    let (mut rt, id, _, stand) = switch_window(Answer::Accept);
    stand.borrow_mut().list = None;
    ready(&mut rt, &id);
    press_board(&mut rt);
    let failed = persona_failure(&name(&rt, &id));
    wait_for(&mut rt, "the failed reread", |rt| {
        toggle_at(rt, &host)
            .is_some_and(|toggle| toggle.switch.state == SwitchState::Awaiting { failed: true })
    });
    for copy in [BOARD_COPY, SECOND_BOARD] {
        assert_eq!(
            outcome_of(&mut rt, copy),
            Some(failed.clone()),
            "{copy} shows the failed read, never a refusal"
        );
    }
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    assert!(
        drawn(&rt, &key).is_some_and(|switch| switch.disabled),
        "no second press until a list confirms the first"
    );
}

/// A change after which a press drawn before it must send nothing, and
/// whether the tab still shows the switch afterwards, drawn anew.
type Change = (&'static str, bool, fn(&mut Runtime<App>, &str));

/// A press kept from the board copy's disclosure, delivered after any of
/// these changed, sends nothing and asks the gate nothing. Where the tab
/// still shows the switch, the press drawn after the change sends once, so
/// the kept press failed for the change alone.
#[test]
fn a_switch_press_drawn_before_a_change_sends_nothing() {
    let cases: [Change; 7] = [
        ("another tab shown", false, |rt, _| show_tab(rt, Tab::Tools)),
        ("the disclosure closed", false, |rt, _| {
            rt.update(|s, tx| tab::turn_copy(s, BOARD_COPY, tx));
        }),
        ("the list linking the copy no more", false, |rt, id| {
            let agent = id.to_owned();
            rt.update(move |s, _| {
                let list = list_with(&agent, |row| {
                    if row["package"] == BOARD {
                        row["flow_ids"] = json!([]);
                    }
                });
                hold(s, &agent, flow_scenes::copies_flows(&agent, 0), &list);
            });
        }),
        ("the persona no longer allowing it", false, |rt, id| {
            let agent = id.to_owned();
            rt.update(move |s, _| {
                let list = list_with(&agent, |row| {
                    if row["package"] == BOARD {
                        row["can_turn_off"] = json!(false);
                    }
                });
                hold(s, &agent, flow_scenes::copies_flows(&agent, 0), &list);
            });
        }),
        ("the persona's version", true, |rt, id| {
            let agent = id.to_owned();
            rt.update(move |s, _| {
                let mut list = flow_scenes::list_reply(&agent);
                list["result"]["persona"]["sha256"] = json!("a later version");
                hold(s, &agent, flow_scenes::copies_flows(&agent, 0), &list);
            });
        }),
        ("the declaration's version", true, |rt, id| {
            let agent = id.to_owned();
            rt.update(move |s, _| {
                let list = list_with(&agent, |row| {
                    if row["package"] == BOARD {
                        row["declared_version"] = json!(2);
                    }
                });
                hold(s, &agent, flow_scenes::copies_flows(&agent, 0), &list);
            });
        }),
        ("another page covering it", false, |rt, _| {
            rt.update(|s, tx| {
                let read = opened(s, crate::state::FIRST)
                    .and_then(|page| page.draft.as_ref())
                    .map(|draft| draft.read().clone())
                    .unwrap();
                cover(s, Opened::preview("Preview", None, read), SAVE, tx);
            });
            settle(rt, 2);
        }),
    ];
    let host = Host::Copy(BOARD_COPY.into());
    for (case, still, change) in cases {
        let (mut rt, id, writes, _) = switch_window(Answer::Accept);
        open_copy(&mut rt, BOARD_COPY);
        let stale = toggle_at(&rt, &host).expect("the board copy's switch");
        change(&mut rt, &id);
        settle(&mut rt, 2);
        deliver(&mut rt, stale.clone());
        assert!(writes.borrow().is_empty(), "{case}: the stale press sent");
        assert!(
            crate::gate::take_attempted().is_empty(),
            "{case}: the stale press reached the gate"
        );
        if still {
            let fresh =
                toggle_at(&rt, &host).unwrap_or_else(|| panic!("{case}: the switch is drawn anew"));
            assert_ne!(fresh, stale, "{case}");
            deliver(&mut rt, fresh);
            assert_eq!(
                writes.borrow().len(),
                2,
                "{case}: the press drawn now and its reread"
            );
        }
    }
    // The same press with nothing changed goes out, so each case above
    // fails for its change alone.
    let (mut rt, _, writes, _) = switch_window(Answer::Accept);
    open_copy(&mut rt, BOARD_COPY);
    let fresh = toggle_at(&rt, &host).unwrap();
    deliver(&mut rt, fresh);
    assert_eq!(writes.borrow().len(), 2, "the fresh press and its reread");
    // Drawn when the Alfonso was reached another way, it sends nothing.
    let (mut rt, _, writes, _) = switch_window(Answer::Accept);
    open_copy(&mut rt, BOARD_COPY);
    let mut moved = toggle_at(&rt, &host).unwrap();
    moved.stamp.binding = moved.stamp.binding.map(|number| number + 1);
    deliver(&mut rt, moved);
    assert!(writes.borrow().is_empty(), "another binding's press sent");
    // Delivered in another window, which shows no page, nothing is sent and
    // the link to the Flows place leaves the first window's page open.
    let (mut rt, _, writes, _) = switch_window(Answer::Accept);
    open_copy(&mut rt, BOARD_COPY);
    let drawn_here = toggle_at(&rt, &host).unwrap();
    let opening = opened(&rt.state, crate::state::FIRST)
        .unwrap()
        .opening
        .clone();
    rt.update(|s, _| s.open_test_window("b"));
    rt.set_window_key(Some("b"));
    rt.update(move |s, tx| {
        tab::press_switch(s, &drawn_here, tx);
        tab::open_in_flows(s, &opening, BOARD_COPY, tx);
    });
    rt.set_window_key(None);
    settle(&mut rt, 2);
    assert!(writes.borrow().is_empty(), "another window's press sent");
    assert!(opened(&rt.state, crate::state::FIRST).is_some());
    assert_eq!(rt.state.data.flows.picked, None);
}

#[test]
fn an_absent_persona_version_is_not_a_literal_dash_in_a_switch_key() {
    let (mut rt, _, _, _) = switch_window(Answer::Never);
    open_copy(&mut rt, BOARD_COPY);
    let mut toggle = toggle_at(&rt, &Host::Copy(BOARD_COPY.into())).unwrap();
    toggle.stamp.configured.0.version = None;
    let absent = tab::switch_identity_key(&toggle);
    toggle.stamp.configured.0.version = Some("-".into());
    assert_ne!(absent, tab::switch_identity_key(&toggle));
}

/// A pointer release goes to the handler in the latest frame. A switch may
/// still be under the pointer after the persona changed versions.
#[test]
fn holding_a_switch_over_a_persona_update_is_not_a_new_press() {
    let (mut rt, agent, writes, _) = switch_window(Answer::Never);
    let host = Host::Copy(BOARD_COPY.into());
    open_copy(&mut rt, BOARD_COPY);
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    rt.frame(1.);
    let old = toggle_at(&rt, &host).unwrap();
    let [x, y, w, h] = crate::screen_tests::rect_of(&rt, &switch_key(&host)).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    let id = agent.clone();
    rt.update(move |s, _| {
        let mut list = flow_scenes::list_reply(&id);
        list["result"]["persona"]["sha256"] = json!("a later version");
        hold(s, &id, flow_scenes::copies_flows(&id, 0), &list);
    });
    settle(&mut rt, 3);
    assert_ne!(old, toggle_at(&rt, &host).unwrap());
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        writes.borrow().is_empty(),
        "the release sent {:?}",
        writes.borrow()
    );
    assert!(crate::gate::take_attempted().is_empty());
    rt.frame(1.);
    press_board(&mut rt);
    assert_eq!(
        *writes.borrow(),
        [(
            Op::CorePersonaFlowsOverride,
            json!({"agent":agent,"package":BOARD,"disabled":true})
        )]
    );
}

/// A window a script drives sends no switch.
#[test]
fn a_look_only_window_sends_no_switch() {
    let (mut rt, id, writes, _) = switch_window(Answer::Accept);
    open_copy(&mut rt, BOARD_COPY);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press_board(&mut rt);
    assert!(writes.borrow().is_empty());
    assert_eq!(
        crate::gate::take_attempted(),
        [Operation::persona_flow(&id, BOARD, false)],
        "the press asked the gate, which refused it"
    );
    assert!(crate::gate::take_authorized().is_empty());
}

/// Turn on, on the row of a declaration the persona turned off with no
/// copy, keeps one row waiting for the flow to return, with its Turn off,
/// and the page asks for the list again when the Alfonso's flows change;
/// once a list names the returned copy, the row goes.
#[test]
fn turn_on_keeps_a_row_waiting_until_the_copy_returns() {
    let (mut rt, id, writes, stand) = switch_window(Answer::Accept);
    let on_again = list_with(&id, |row| {
        if row["package"] == CLEANUP {
            // This scenario exercises a reversible optional declaration.
            row["need"] = json!("optional");
            row["can_turn_on"] = json!(false);
            row["can_turn_off"] = json!(true);
            row["off"] = json!(false);
            row["state"] = json!("pending");
        }
    });
    stand.borrow_mut().list = Some(on_again.clone());
    let host = Host::Declaration(CLEANUP.into());
    let key = switch_key(&host);
    wait_for(&mut rt, "the cleanup's Turn on", |rt| {
        toggle_at(rt, &host).is_some_and(|toggle| toggle.switch.request.clear)
    });
    assert!(rt.state.windows.first().dialog.is_some());
    assert_eq!(marked_agent(&rt.state, crate::state::FIRST), None);
    press_in(&mut rt, &declared_key(CLEANUP), &key);
    assert_eq!(
        writes.borrow()[0],
        (
            Op::CorePersonaFlowsOverride,
            json!({"agent": id, "package": CLEANUP, "clear": true})
        )
    );
    wait_for(&mut rt, "the row waiting for the flow", |rt| {
        entries(rt).iter().any(|entry| {
            entry.key == declared_key(CLEANUP)
                && matches!(&entry.part, Part::Declaration(row) if row.state == RETURNING)
        })
    });
    let turn_off = toggle_at(&rt, &host).expect("the waiting row keeps a switch");
    assert!(!turn_off.switch.request.clear && turn_off.switch.pressable);
    assert_eq!(
        marked_agent(&rt.state, crate::state::FIRST),
        Some(id.clone()),
        "its overview's changes make the list due"
    );

    // The copy returns, and a list read after that names it.
    let agent = id.clone();
    rt.update(move |s, _| {
        let mut flows = flow_scenes::copies_flows(&agent, 0);
        let mut back = flows
            .iter()
            .find(|flow| flow["flow_id"] == BOARD_COPY)
            .unwrap()
            .clone();
        back["flow_id"] = json!("sample-cleanup_back");
        back["persona"]["package"] = json!(CLEANUP);
        flows.push(back);
        let mut list = on_again.clone();
        for row in list["result"]["flows"].as_array_mut().unwrap() {
            if row["package"] == CLEANUP {
                row["flow_ids"] = json!(["sample-cleanup_back"]);
                row["state"] = json!("on");
            }
        }
        hold(s, &agent, flows, &list);
    });
    wait_for(&mut rt, "the waiting row gone", |rt| {
        marked_agent(&rt.state, crate::state::FIRST).is_none()
            && !entries(rt)
                .iter()
                .any(|entry| entry.key == declared_key(CLEANUP))
    });
}

/// From the keyboard, Return on the focused switch sends the shown
/// override once, through the gate, as a click does.
#[test]
fn return_on_a_switch_sends_it_once() {
    let (mut rt, id, writes, _) = switch_window(Answer::Accept);
    open_copy(&mut rt, BOARD_COPY);
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    let key = switch_key(&Host::Copy(BOARD_COPY.into()));
    rt.update(move |_, tx| tx.focus(&key, true));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Enter));
    settle(&mut rt, 3);
    assert_eq!(
        *writes.borrow(),
        [
            (
                Op::CorePersonaFlowsOverride,
                json!({"agent": id, "package": BOARD, "disabled": true})
            ),
            (Op::CorePersonaFlowsList, json!({"agent": id})),
        ],
        "Return sends one change followed by the same list read as a click"
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Operation::persona_flow(&id, BOARD, false)]
    );
}

/// Open in Flows, from a copy's disclosure on a page with nothing unsaved,
/// closes the page and the details under it and shows the copy picked in
/// the Flows place; the Catalog doesn't open and nothing is sent.
#[test]
fn open_in_flows_closes_the_dialogs_and_picks_the_copy() {
    let (mut rt, _, writes, _) = switch_window(Answer::Accept);
    open_copy(&mut rt, BOARD_COPY);
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    let link = drawn(&rt, &open_key(BOARD_COPY)).expect("the link");
    assert_eq!(link.role, "link");
    assert_eq!(link.label.as_deref(), Some(OPEN_IN_FLOWS));
    assert_eq!(link_says(&rt), Some((false, None)));
    press(&mut rt, &open_key(BOARD_COPY));
    let s = &rt.state;
    let window = s.windows.first();
    assert!(window.dialog.is_none() && window.covered_dialogs.is_empty());
    assert_eq!(s.data.flows.picked.as_deref(), Some(BOARD_COPY));
    let shown = s.shown_panes(crate::state::FIRST);
    assert!(shown.iter().any(|(_, c)| *c == Component::Flows));
    assert!(!shown.iter().any(|(_, c)| *c == Component::Catalog));
    assert!(writes.borrow().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

/// Whether the link is disabled for a screen reader, and why it says it
/// is; none while it isn't drawn.
fn link_says(rt: &Runtime<App>) -> Option<(bool, Option<String>)> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::Link && node.label() == Some(OPEN_IN_FLOWS))
        .map(|(_, node)| (node.is_disabled(), node.description().map(str::to_owned)))
}

/// Something unsaved, staged on the page in the first window.
type Unsaved = (&'static str, fn(&mut App));

fn page_mut(s: &mut App) -> &mut Opened {
    opened_mut(s, crate::state::FIRST).expect("the page is open")
}

/// A capability unchecked on Tools.
fn uncheck_a_tool(s: &mut App) {
    let item = Item::capability("aft:code.ast_grep/v1");
    let draft = page_mut(s).draft.as_mut().unwrap();
    assert!(draft.toggle(&item, false), "the tool is checkable");
}

/// The tool unchecked and its Save sent, with no answer yet. Gives the
/// batch sent.
fn start_save(s: &mut App) -> alfonso_core::wire::agent_details::Request {
    uncheck_a_tool(s);
    let page = page_mut(s);
    let agent = page.agent.clone().unwrap();
    let batch = page.draft.as_ref().unwrap().batch().unwrap();
    let (_, request) = page
        .save
        .request_batch(&agent, &batch, || "the-key".into())
        .unwrap();
    page.save.start_batch(batch, request.clone());
    request
}

fn saving(s: &mut App) {
    start_save(s);
}

/// The Save sent, answered as not confirmed yet.
fn unconfirmed(s: &mut App) {
    let request = start_save(s);
    let page = page_mut(s);
    let answered = page.save.finish_batch(
        page.draft.as_mut().unwrap(),
        &request,
        Err(Refused::FlowUnconfirmed),
    );
    assert!(answered.is_some(), "the batch on its way answered");
}

/// Open in Flows takes no press while the page holds a change on another
/// tab, a staged plugin or ability, a Save on its way or one not yet
/// confirmed: drawn disabled, with why for a screen reader, it does nothing
/// by pointer, by key, or as a press drawn before the change arrived.
/// Everything staged, the Save's attempt and its key stay as they were.
#[test]
fn open_in_flows_waits_while_anything_is_unsaved() {
    let cases: [Unsaved; 5] = [
        ("a tool unchecked", uncheck_a_tool),
        ("a plugin switched", |s| {
            let list = super::super::scenes::plugin_list("granted");
            let agent = page_mut(s).agent.clone().unwrap();
            super::super::scenes::hold_plugins(s, &agent, list.clone());
            assert!(
                page_mut(s)
                    .switches
                    .toggle(&list, "@cortexkit/plugin-drive")
            );
        }),
        ("an ability ticked", |s| {
            use alfonso_core::wire::ability_access;
            let list = ability_access::listed(
                crate::dialog::persona_config::ability_scenes::reply("list.none").as_bytes(),
            )
            .unwrap();
            let agent = page_mut(s).agent.clone().unwrap();
            Shown::apply(&mut s.data.configurations, |held| {
                held.set_abilities(&agent, Ok(list.clone()), Default::default());
                true
            });
            let ability = crate::dialog::persona_config::ability_scenes::CALENDAR;
            assert!(page_mut(s).abilities.toggle(&list, ability));
        }),
        ("a Save on its way", saving),
        ("a Save not confirmed", unconfirmed),
    ];
    for (case, stage) in cases {
        let (mut rt, _, writes, _) = switch_window(Answer::Accept);
        open_copy(&mut rt, BOARD_COPY);
        let opening = opened(&rt.state, crate::state::FIRST)
            .unwrap()
            .opening
            .clone();
        // Drawn while nothing was unsaved, pressed after the change.
        let queued = opening.clone();
        rt.update(move |s, tx| {
            stage(s);
            tab::open_in_flows(s, &queued, BOARD_COPY, tx);
        });
        settle(&mut rt, 2);
        let kept = |rt: &Runtime<App>| {
            let page = opened(&rt.state, crate::state::FIRST)?;
            Some((
                page.opening.clone(),
                page.draft.as_ref()?.changes(),
                page.save.clone(),
            ))
        };
        let before = kept(&rt).unwrap_or_else(|| panic!("{case}: the page closed"));
        bring(&mut rt, &tab::facts_key(BOARD_COPY));
        assert_eq!(
            link_says(&rt),
            Some((true, Some(SAVE_FIRST.to_owned()))),
            "{case}: drawn disabled, saying why"
        );
        press_in(&mut rt, &tab::facts_key(BOARD_COPY), &open_key(BOARD_COPY));
        let link = open_key(BOARD_COPY);
        rt.update(move |_, tx| tx.focus(&link, true));
        settle(&mut rt, 2);
        rt.key(KeyEvent::from(Key::Enter));
        rt.key(KeyEvent::from(Key::Text(" ".into())));
        settle(&mut rt, 3);
        assert_eq!(kept(&rt), Some(before), "{case}: everything stays");
        assert!(
            holds_changes(&rt.state, opened(&rt.state, crate::state::FIRST).unwrap()),
            "{case}: still unsaved"
        );
        assert_eq!(rt.state.data.flows.picked, None, "{case}: no flow picked");
        assert_eq!(
            link_says(&rt),
            Some((true, Some(SAVE_FIRST.to_owned()))),
            "{case}: still disabled"
        );
        assert!(writes.borrow().is_empty(), "{case}: nothing sent");
        assert!(crate::gate::take_attempted().is_empty(), "{case}");
    }
}

/// The automatic kinds' total on Automatic's closed heading, and the split
/// of Active's count, as the list has them now.
fn counts(rt: &Runtime<App>) -> (Option<String>, Option<String>) {
    let mut group = None;
    let mut split = None;
    for entry in entries(rt) {
        match entry.part {
            Part::Group(head) if head.group == tab::Group::Automatic => {
                group = head.active.map(|count| count.words);
            }
            Part::Heading(heading) if heading.section == tab::Section::Active => {
                split = heading.split;
            }
            _ => {}
        }
    }
    (group, split)
}

/// After an accepted Turn off whose list read again fails, the copies stay
/// listed as last read, each saying the read failed, but nothing is
/// counted or offered from that stale list: no kind's total on its group,
/// no split of Active's count, and no switch a press or the keyboard can
/// reach. A list read later puts the total and the switch back.
#[test]
fn rows_after_a_failed_reread_keep_their_words_but_no_count_or_switch() {
    let (mut rt, id, _, stand) = switch_window(Answer::Accept);
    stand.borrow_mut().list = None;
    let host = Host::Copy(BOARD_COPY.into());
    let (group, split) = counts(&rt);
    assert!(
        group.is_some(),
        "before: Automatic counts its active copies"
    );
    let listed_before: Vec<String> = entries(&rt)
        .into_iter()
        .filter_map(|entry| match entry.part {
            Part::Copy(copy) => Some(copy.id),
            _ => None,
        })
        .collect();
    open_copy(&mut rt, BOARD_COPY);
    press_board(&mut rt);
    wait_for(&mut rt, "the failed reread", |rt| {
        toggle_at(rt, &host)
            .is_some_and(|toggle| toggle.switch.state == SwitchState::Awaiting { failed: true })
    });
    let failed = persona_failure(&rt.state.agent(&id).unwrap().name);
    assert_eq!(
        outcome_of(&mut rt, BOARD_COPY),
        Some(failed),
        "the read's failure"
    );
    rt.update(|s, tx| tab::turn_copy(s, BOARD_COPY, tx));
    settle(&mut rt, 3);
    let listed_after: Vec<String> = entries(&rt)
        .into_iter()
        .filter_map(|entry| match entry.part {
            Part::Copy(copy) => Some(copy.id),
            _ => None,
        })
        .collect();
    assert_eq!(listed_after, listed_before, "the copies stay as last read");
    assert_eq!(
        counts(&rt),
        (None, None),
        "no total or split from a stale list (before: {group:?}, {split:?})"
    );
    open_copy(&mut rt, BOARD_COPY);
    let facts = entries(&rt)
        .into_iter()
        .find(|entry| entry.key == tab::facts_key(BOARD_COPY))
        .expect("the disclosure");
    assert!(
        !facts.controls().contains(&switch_key(&host)),
        "the keyboard skips the switch"
    );
    bring(&mut rt, &tab::facts_key(BOARD_COPY));
    assert!(drawn(&rt, &switch_key(&host)).is_some_and(|switch| switch.disabled));

    let agent = id.clone();
    rt.update(move |s, _| {
        let list = flow_scenes::list_reply(&agent);
        hold(s, &agent, flow_scenes::copies_flows(&agent, 0), &list);
    });
    settle(&mut rt, 3);
    assert!(
        toggle_at(&rt, &host).is_some_and(|toggle| toggle.switch.pressable),
        "a list read later offers the switch again"
    );
    rt.update(|s, tx| tab::turn_copy(s, BOARD_COPY, tx));
    settle(&mut rt, 3);
    assert!(counts(&rt).0.is_some(), "and counts again");
}
