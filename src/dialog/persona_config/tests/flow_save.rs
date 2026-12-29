//! Save from the details' Automations page, in a window over Prefrontal's pinned
//! v1.8 `installed_unlisted_catalog_flow` read, whose one Catalog flow
//! (`@cortexkit/flow-memory-keeper-list`, in `other.flows`) the tab shows
//! under Ready to add from the Catalog. A press on that row's check and one
//! on Save send the batch built from the row as shown: the Alfonso, the
//! package, the revision read and a key of the opening's own. The stand-in
//! for Prefrontal answers `agent.configure` with the reply bodies of the
//! six pinned flow outcomes, by operation; the same key comes back on a
//! retry, a second window's own opening keeps another, and a newer read
//! settles an attempt or makes the next press a new request.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::panes::persona_config::{Check, Item, Tab, refusal_words};
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::{Hint, HintKind, Refused};
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::flows::entries;
use super::*;
use crate::dialog::details::tests::{Calls, default_reply, press, sent, show};
use crate::dialog::persona_config::flows::{Group, Kind, Part, Section, turn_group};
use crate::screen_tests::{rect_of, settle};

const SAMPLES: &str = include_str!("../../../../fixtures/agent-configuration-v1.8/samples.json");
const SWITCHES: &str = include_str!("../../../../fixtures/plugin-access-v1.8/switch.json");
const DECLINES: &str =
    include_str!("../../../../fixtures/plugin-access-v1.8/switch-confirmation-refusals.json");

/// The Catalog flow `installed_unlisted_catalog_flow` lists, unchecked, in
/// `other.flows`: the tab's one Ready row.
const READY: &str = "@cortexkit/flow-memory-keeper-list";
/// The revision `installed_unlisted_catalog_flow` was read at.
const READ_AT: u64 = 1;
const DRIVE: &str = "@cortexkit/plugin-drive";

/// One of the pinned v1.8 cases: its request and its reply.
fn case(name: &str) -> Value {
    let samples: Value = serde_json::from_str(SAMPLES).expect("the pinned v1.8 samples read");
    samples[name].clone()
}

/// The pinned `installed_unlisted_catalog_flow` read as Prefrontal's route
/// answers it.
fn unlisted() -> Value {
    case("installed_unlisted_catalog_flow")["reply"].clone()
}

/// A composite of `installed_unlisted_catalog_flow` for tests only: the
/// same read with two fields rewritten, `result.revision` set to
/// `revision` and, when `holds_ready`, the Ready row's `checked` set true,
/// as a later read would be once the check was saved.
fn unlisted_at(revision: u64, holds_ready: bool) -> Value {
    let mut reply = unlisted();
    reply["result"]["revision"] = json!(revision);
    let rows = reply["result"]["other"]["flows"]
        .as_array_mut()
        .expect("its other flows");
    let row = rows
        .iter_mut()
        .find(|row| row["package"] == READY)
        .expect("the Catalog flow");
    row["checked"] = json!(holds_ready);
    reply
}

/// The stand-in for Prefrontal and Service Connections: the configuration
/// it answers a read with, and how it answers each `agent.configure` (by
/// the name of a pinned v1.8 case) and each plugin switch.
struct Stand {
    read: Value,
    configure: Box<dyn FnMut(&Value) -> &'static str>,
    switch: Value,
}

type Shared = Rc<RefCell<Stand>>;

/// Answers each `agent.configure` with the cases `names`, in turn.
fn in_turn(names: &[&'static str]) -> Box<dyn FnMut(&Value) -> &'static str> {
    let mut names: VecDeque<&'static str> = names.iter().copied().collect();
    Box::new(move |params| {
        names
            .pop_front()
            .unwrap_or_else(|| panic!("an unexpected agent.configure {params}"))
    })
}

/// A pinned reply as the connection gives it: a module's refusal, which
/// carries a `code`, or the bytes of anything else.
fn delivered(reply: Value) -> Result<Vec<u8>, subc_client_rs::CallError> {
    if reply.get("code").is_some() {
        return Err(subc_client_rs::CallError::Module(
            serde_json::from_value(reply).expect("a recorded refusal"),
        ));
    }
    Ok(reply.to_string().into_bytes())
}

/// The details of the sample Alfonso with the page open over them on its
/// Flows tab, Prefrontal answering every configuration read with `read`
/// and each Save with `configure`, and Service Connections granting each
/// plugin switch. Gives the calls made, the reads included.
fn save_window(
    read: Value,
    configure: Box<dyn FnMut(&Value) -> &'static str>,
) -> (Runtime<App>, String, Calls, Shared) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let switches: Value = serde_json::from_str(SWITCHES).expect("the pinned switches read");
    let stand = Rc::new(RefCell::new(Stand {
        read,
        configure,
        switch: switches["grant"].clone(),
    }));
    let (seen, answers) = (calls.clone(), stand.clone());
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::CoreAgentConfiguration => answers.borrow().read.clone(),
                Op::CoreAgentConfigure => {
                    let name = (answers.borrow_mut().configure)(&params);
                    case(name)["reply"].clone()
                }
                Op::PluginAccessGrant | Op::PluginAccessRevoke => answers.borrow().switch.clone(),
                _ => return default_reply(&seen, op, params),
            };
            seen.borrow_mut().push((op, params));
            delivered(reply)
        }));
    });
    show(&mut rt, &id);
    wait_for(&mut rt, "what it is made of", |rt| {
        crate::dialog::details::tests::made_of_shown(rt)
    });
    crate::dialog::details::tests::turn_to(
        &mut rt,
        alfonso_core::panes::details_dialog::window::Part::Tools,
    );
    wait_for(&mut rt, "the page's read", |rt| {
        page_open(rt)
            && opened(&rt.state, crate::state::FIRST).is_some_and(|page| page.draft.is_some())
    });
    show_tab(&mut rt, Tab::Flows);
    wait_for(&mut rt, "the Ready row", |rt| {
        rect_of(rt, &ready_check()).is_some()
    });
    crate::gate::take_authorized();
    crate::gate::take_attempted();
    (rt, id, calls, stand)
}

/// The key of the Ready row's check.
fn ready_check() -> String {
    control_key(&Item::flow(READY), "check")
}

/// Where the row of the flow `package` stands in the tab's list now: the
/// section it is listed under, and the row.
fn row_of(rt: &Runtime<App>, package: &str) -> Option<(Section, Kind)> {
    let mut section = None;
    for entry in entries(rt) {
        match entry.part {
            Part::Heading(heading) => section = Some(heading.section),
            Part::Kind(kind) | Part::Choice(kind) if kind.row.item == Item::flow(package) => {
                return Some((section?, kind));
            }
            _ => {}
        }
    }
    None
}

/// Brings the item keyed `item` into the shown tab's view.
fn bring(rt: &mut Runtime<App>, item: String) {
    let list = list_key(shown_tab(rt));
    rt.update(move |_, tx| tx.scroll_into_view_in(list, item));
    settle(rt, 3);
}

/// Moves the gate's clock, and the window's frames, on more than the time
/// two clicks make a double click in, so the next click on a control
/// clicked a moment ago is a press of its own, not the second click of a
/// double click, which the gate takes for no press.
fn later(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.gate_clock += 1.);
    settle(rt, 40);
}

/// A pointer's press on the Ready row's check.
fn check_ready(rt: &mut Runtime<App>) {
    bring(rt, format!("persona-config-flows-kind-{READY}"));
    press(rt, &ready_check());
    wait_for(rt, "the Ready row checked", |rt| {
        row_of(rt, READY).is_some_and(|(_, kind)| kind.row.check == Check::On)
    });
}

/// The page's draft in the first window: its changes and the revision it
/// was read at.
fn draft_now(rt: &Runtime<App>) -> (Vec<alfonso_core::wire::agent_configuration::Change>, u64) {
    let draft = opened(&rt.state, crate::state::FIRST)
        .expect("the page is open")
        .draft
        .as_ref()
        .expect("the page holds a read");
    (draft.changes(), draft.read().revision.expect("a revision"))
}

/// The one change the Ready row's check makes, as Prefrontal is sent it.
fn ready_change() -> Value {
    json!([{"kind": "flow", "id": READY, "checked": true}])
}

/// The key of the batch `params`.
fn key_of(params: &Value) -> String {
    params["requestKey"]
        .as_str()
        .filter(|key| !key.is_empty())
        .unwrap_or_else(|| panic!("the batch carries a key: {params}"))
        .to_owned()
}

/// Asserts the Ready row stands as checked and changed, in Ready still,
/// and the draft holds that one change against the revision read.
fn ready_staged(rt: &Runtime<App>, case: &str) {
    let (section, kind) = row_of(rt, READY).unwrap_or_else(|| panic!("{case}: the Ready row"));
    assert_eq!(section, Section::Ready, "{case}: the row stays in Ready");
    assert_eq!(kind.row.check, Check::On, "{case}: still checked");
    assert!(kind.row.changed, "{case}: still marked changed");
    let (changes, revision) = draft_now(rt);
    assert_eq!(changes.len(), 1, "{case}: the draft keeps its change");
    assert_eq!(changes[0].id, READY, "{case}");
    assert_eq!(revision, READ_AT, "{case}: the draft's revision");
}

/// The words the page's foot says for Prefrontal's refusal `refused`.
fn says(refused: &Refused) -> String {
    refusal_words(refused).into_owned()
}

fn details_again(rt: &Runtime<App>) -> bool {
    super::page_done(rt)
}

/// The Ready row's check, pressed by pointer, only changes the draft and
/// leaves the row in Ready. One press on Save then sends the batch built
/// from that row as shown, once: this Alfonso, the row's package checked,
/// the revision the row was read at and a key, which is exactly what the
/// window's gate let through. The pinned applied reply closes the page and
/// reads the configuration again.
#[test]
fn save_from_the_ready_row_sends_the_row_as_shown_once() {
    let (mut rt, id, calls, _) = save_window(unlisted(), in_turn(&["flow_change_applied"]));
    let (section, kind) = row_of(&rt, READY).expect("the Ready row");
    assert_eq!(section, Section::Ready);
    assert_eq!((kind.row.check, kind.row.checkable), (Check::Off, true));
    check_ready(&mut rt);
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    assert!(
        sent(&calls, Op::CoreAgentConfigure).is_empty(),
        "checking sends nothing"
    );
    ready_staged(&rt, "checked");
    let reads = sent(&calls, Op::CoreAgentConfiguration).len();
    press(&mut rt, SAVE);
    let batches = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(batches.len(), 1, "one press, one batch");
    let batch = &batches[0];
    assert_eq!(batch["agentId"], json!(id));
    assert_eq!(batch["changes"], ready_change());
    assert_eq!(batch["expectedRevision"], json!(READ_AT));
    let key = key_of(batch);
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one authorization");
    assert_eq!(
        (authorized[0].kind, authorized[0].target.as_str()),
        ("agent.configure", id.as_str())
    );
    assert!(
        authorized[0].choice.contains(&key),
        "the gate let through this very batch: {}",
        authorized[0].choice
    );
    wait_for(&mut rt, "the details again", details_again);
    wait_for(&mut rt, "a read after the save", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() > reads
    });
    settle(&mut rt, 20);
    assert_eq!(
        sent(&calls, Op::CoreAgentConfigure).len(),
        1,
        "never sent again"
    );
}

#[test]
fn saving_an_on_demand_automation_announces_that_it_needs_setup() {
    let daily = |revision, checked| {
        let mut reply = unlisted_at(revision, checked);
        let flow = reply["result"]["other"]["flows"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["package"] == READY)
            .unwrap();
        flow["title"] = json!("Daily check-in");
        flow["runs"] = json!("on_demand");
        reply
    };
    let (mut rt, id, calls, stand) =
        save_window(daily(READ_AT, false), in_turn(&["flow_change_applied"]));
    check_ready(&mut rt);
    let applied = case("flow_change_applied")["reply"]["result"]["revision"]
        .as_u64()
        .expect("the revision confirmed by Save");
    stand.borrow_mut().read = daily(applied, true);
    press(&mut rt, SAVE);
    let name = rt.state.agent(&id).unwrap().name.clone();
    let saved = format!(
        "Saved. {name} can set up “Daily check-in” from its next message on. Ask {name} for it."
    );
    wait_for(&mut rt, "the Save's setup instructions", |rt| {
        text(rt, &saved)
    });
    let status = crate::dialog::details::tests::element(&rt, |e| e.text.as_deref() == Some(&saved))
        .expect("the receipt");
    assert_eq!(status.role, "status");
    wait_for(&mut rt, "the checked configuration", |rt| {
        draft_now(rt).1 == applied
    });
    bring(
        &mut rt,
        crate::dialog::persona_config::flows::group_key(Group::OnDemand),
    );
    let caption = format!(
        "These run only after {name} sets one up. Ask {name} for it. {name} can use the same automation more than once."
    );
    assert!(text(&rt, &caption));
    assert!(text(&rt, &saved), "the refresh doesn't remove the receipt");
    crate::dialog::details::tests::turn_to(
        &mut rt,
        alfonso_core::panes::details_dialog::window::Part::About,
    );
    assert!(!text(&rt, &saved));
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
}

/// From the keyboard: Space on the Ready row's check, which holds the
/// keyboard, and the Save chord send the same batch as the pointer does.
#[test]
fn the_keyboard_checks_the_ready_row_and_saves_it() {
    let (mut rt, id, calls, _) = save_window(unlisted(), in_turn(&["flow_change_applied"]));
    bring(&mut rt, format!("persona-config-flows-kind-{READY}"));
    let check = ready_check();
    rt.update(move |_, tx| crate::ui::focus(tx, check));
    settle(&mut rt, 2);
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    wait_for(&mut rt, "the Ready row checked", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    ready_staged(&rt, "checked by key");
    crate::screen_tests::press_return(&mut rt, true);
    wait_for(&mut rt, "the chord's batch", |_| {
        sent(&calls, Op::CoreAgentConfigure).len() == 1
    });
    let batch = &sent(&calls, Op::CoreAgentConfigure)[0];
    assert_eq!(
        (
            &batch["agentId"],
            &batch["changes"],
            &batch["expectedRevision"]
        ),
        (&json!(id), &ready_change(), &json!(READ_AT))
    );
    key_of(batch);
    wait_for(&mut rt, "the details again", details_again);
}

/// Each of the six pinned flow outcomes, injected as the reply to the Ready
/// row's batch. Applied closes the page and reads again. Every refusal
/// leaves the page open with its own words, the row checked and changed in
/// Ready, the draft's one change against the revision read, and nothing
/// sent again or read again by the app on its own.
#[test]
fn each_pinned_outcome_lands_on_the_ready_rows_save() {
    let refusals = [
        ("flow_change_must_be_alone", Refused::FlowAlone),
        ("flow_change_unconfirmed", Refused::FlowUnconfirmed),
        ("flow_change_pending", Refused::FlowPending),
        ("flow_not_installed", Refused::FlowNotInstalled),
        ("flow_change_refused", Refused::FlowRefused),
    ];
    for (name, refused) in refusals {
        let (mut rt, _, calls, _) = save_window(unlisted(), in_turn(&[name]));
        check_ready(&mut rt);
        let reads = sent(&calls, Op::CoreAgentConfiguration).len();
        press(&mut rt, SAVE);
        let words = says(&refused);
        wait_for(&mut rt, name, |rt| {
            note(rt).as_deref() == Some(words.as_str())
        });
        settle(&mut rt, 30);
        assert!(page_open(&rt), "{name}: the page stays open");
        assert_eq!(shown_tab(&rt), Tab::Flows, "{name}: on its tab");
        ready_staged(&rt, name);
        assert_eq!(
            sent(&calls, Op::CoreAgentConfigure).len(),
            1,
            "{name}: never sent again by the app"
        );
        assert_eq!(
            sent(&calls, Op::CoreAgentConfiguration).len(),
            reads,
            "{name}: a refusal reads nothing again"
        );
    }
    let (mut rt, _, calls, _) = save_window(unlisted(), in_turn(&["flow_change_applied"]));
    check_ready(&mut rt);
    let reads = sent(&calls, Op::CoreAgentConfiguration).len();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "applied: the details again", details_again);
    wait_for(&mut rt, "applied: a read after it", |_| {
        sent(&calls, Op::CoreAgentConfiguration).len() > reads
    });
}

/// Not confirmed yet, the page asks for another press; that press sends the
/// identical batch under the same key, which Prefrontal applies.
#[test]
fn an_unconfirmed_save_pressed_again_replays_its_key_and_is_applied() {
    let (mut rt, _, calls, _) = save_window(
        unlisted(),
        in_turn(&["flow_change_unconfirmed", "flow_change_applied"]),
    );
    check_ready(&mut rt);
    press(&mut rt, SAVE);
    let waiting = says(&Refused::FlowUnconfirmed);
    wait_for(&mut rt, "the prompt to press again", |rt| {
        note(rt).as_deref() == Some(waiting.as_str())
    });
    assert!(waiting.ends_with("Press Save again to check."));
    later(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", details_again);
    let batches = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(batches.len(), 2);
    assert_eq!(batches[1], batches[0], "the same batch, key and all");
}

/// Two windows, each with its own Made of page for the same Alfonso. The
/// first window's Save is not confirmed yet; the second window's own check
/// and Save, once its own gate lets the press through, go under another
/// key and Prefrontal answers pending. A press in the second window before
/// its gate settled sends nothing, whatever the first window's gate says.
/// Neither opening's key changes while its batch and revision stand: the
/// second's press again repeats its own, and the first's retry repeats its
/// own, which Prefrontal applies.
#[test]
fn a_second_windows_save_meets_pending_and_each_opening_keeps_its_key() {
    // Prefrontal as the pinned exchange shows it: the first key it hears
    // for the flow is the change under way, not confirmed until that same
    // key comes again; any other key meanwhile is pending.
    let under_way: Rc<RefCell<Option<String>>> = Rc::default();
    let first = under_way.clone();
    let configure = Box::new(move |params: &Value| {
        let key = key_of(params);
        let mut held = first.borrow_mut();
        match held.as_deref() {
            None => {
                *held = Some(key);
                "flow_change_unconfirmed"
            }
            Some(own) if own == key => "flow_change_applied",
            Some(_) => "flow_change_pending",
        }
    });
    let (mut rt, id, calls, _) = save_window(unlisted(), configure);
    check_ready(&mut rt);
    press(&mut rt, SAVE);
    let waiting = says(&Refused::FlowUnconfirmed);
    wait_for(&mut rt, "the first window's prompt", |rt| {
        note(rt).as_deref() == Some(waiting.as_str())
    });
    crate::gate::take_authorized();
    crate::gate::take_attempted();

    rt.update(crate::windows::new_window);
    let keys = rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "one window beside the first");
    let b = keys[0].to_owned();
    let agent = id.clone();
    rt.with_window(&b, |window| {
        window.update(|s, tx| {
            crate::dialog::persona_config::scenes::on_tab(
                s,
                &agent,
                alfonso_core::panes::persona_config::Tab::Tools,
                tx,
            );
            pick_tab(s, Tab::Flows, tx);
        });
        wait_for(window, "the second window's Ready row", |w| {
            rect_of(w, &ready_check()).is_some()
        });
        press(window, &ready_check());
        settle(window, 2);
    })
    .expect("the second window is open");
    let in_b = Some(b.as_str());
    let b_changes = |rt: &Runtime<App>| {
        opened(&rt.state, in_b)
            .and_then(|page| page.draft.as_ref())
            .map(|draft| draft.changes().len())
    };
    assert_eq!(b_changes(&rt), Some(1), "the second page's own check");

    // The second window has only just opened: its gate hasn't settled, so
    // its press sends nothing, though the first window's gate has.
    rt.with_window(&b, |window| press(window, SAVE));
    assert_eq!(sent(&calls, Op::CoreAgentConfigure).len(), 1);
    assert_eq!(crate::gate::take_attempted().len(), 1, "it asked its gate");
    assert!(crate::gate::take_authorized().is_empty(), "which refused");

    let target = b.clone();
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some(target.as_str())).gate = Gate::settled(now);
    });
    let pending = says(&Refused::FlowPending);
    for _ in 0..2 {
        later(&mut rt);
        rt.with_window(&b, |window| {
            settle(window, 40);
            press(window, SAVE);
            settle(window, 3);
        });
    }
    let batches = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(
        batches.len(),
        3,
        "the first window's, then two of the second's"
    );
    let (a_key, b_key) = (key_of(&batches[0]), key_of(&batches[1]));
    assert_ne!(a_key, b_key, "each opening holds a Save of its own");
    assert_eq!(
        batches[2], batches[1],
        "the second's press again: its own key"
    );
    for batch in &batches[1..] {
        assert_eq!(
            (
                &batch["agentId"],
                &batch["changes"],
                &batch["expectedRevision"]
            ),
            (&json!(id), &ready_change(), &json!(READ_AT))
        );
    }
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 2, "the second window's gate, per press");
    assert!(authorized.iter().all(|op| op.choice.contains(&b_key)));
    let b_note = rt
        .with_window(&b, |window| note(window))
        .expect("the second window is open");
    assert_eq!(b_note.as_deref(), Some(pending.as_str()));
    assert_eq!(
        note(&rt).as_deref(),
        Some(waiting.as_str()),
        "the first window still waits"
    );

    later(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the first window's details again", details_again);
    let batches = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(batches.len(), 4);
    assert_eq!(batches[3], batches[0], "the first opening's retry, its key");
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert!(authorized[0].choice.contains(&a_key));
    assert_eq!(b_changes(&rt), Some(1), "the second page keeps its draft");
}

/// After a Save not confirmed yet, a watch hint and the read it brings move
/// the page to a newer revision. When that read already holds the check,
/// the attempt is settled: nothing is left to save and no prompt to press
/// again shows. When it doesn't, the check is still a change but the old
/// prompt is gone, and the next press is a new request, under a new key, at
/// the newer revision.
#[test]
fn a_newer_revision_settles_an_unconfirmed_save_or_makes_the_next_press_new() {
    let waiting = says(&Refused::FlowUnconfirmed);
    for holds_ready in [true, false] {
        let case = if holds_ready {
            "a read holding the check"
        } else {
            "a read without it"
        };
        let (mut rt, id, calls, stand) = save_window(
            unlisted(),
            in_turn(&["flow_change_unconfirmed", "flow_change_applied"]),
        );
        check_ready(&mut rt);
        press(&mut rt, SAVE);
        wait_for(&mut rt, "the prompt to press again", |rt| {
            note(rt).as_deref() == Some(waiting.as_str())
        });
        let first = sent(&calls, Op::CoreAgentConfigure)[0].clone();
        stand.borrow_mut().read = unlisted_at(READ_AT + 1, holds_ready);
        let hint = Hint {
            agent: id.clone(),
            kind: HintKind::Changed,
            revision: Some(READ_AT + 1),
        };
        rt.update(move |s, _| source::hinted(&mut s.data, &hint));
        wait_for(&mut rt, "the newer read on the page", |rt| {
            draft_now(rt).1 == READ_AT + 1
        });
        assert_ne!(
            note(&rt).as_deref(),
            Some(waiting.as_str()),
            "{case}: no prompt to press again"
        );
        if holds_ready {
            assert!(draft_now(&rt).0.is_empty(), "{case}: nothing left to save");
            assert_eq!(note(&rt), None, "{case}");
            // Saved checked, the flow is one of the kinds the Alfonso can
            // use: Available's Automatic group lists it once opened.
            assert!(row_of(&rt, READY).is_none(), "{case}: not ready to add");
            rt.update(|s, tx| turn_group(s, Group::Automatic, tx));
            settle(&mut rt, 3);
            let (section, kind) = row_of(&rt, READY).expect("the saved kind");
            assert_eq!(section, Section::Available, "{case}");
            assert_eq!((kind.row.check, kind.row.changed), (Check::On, false));
            crate::gate::take_attempted();
            later(&mut rt);
            // The details take the bar away with the last change.
            if rect_of(&rt, SAVE).is_some() {
                press(&mut rt, SAVE);
            }
            settle(&mut rt, 10);
            assert_eq!(
                sent(&calls, Op::CoreAgentConfigure).len(),
                1,
                "{case}: Save has nothing to send"
            );
            assert!(
                crate::gate::take_attempted().is_empty(),
                "{case}: so it asks the gate nothing"
            );
            continue;
        }
        assert_eq!(note(&rt).as_deref(), Some("1 change"), "{case}");
        let (section, kind) = row_of(&rt, READY).expect("the Ready row");
        assert_eq!(section, Section::Ready, "{case}");
        assert!(kind.row.changed, "{case}");
        later(&mut rt);
        press(&mut rt, SAVE);
        wait_for(&mut rt, "the details again", details_again);
        let batches = sent(&calls, Op::CoreAgentConfigure);
        assert_eq!(batches.len(), 2, "{case}");
        assert_eq!(batches[1]["changes"], ready_change());
        assert_eq!(batches[1]["expectedRevision"], json!(READ_AT + 1));
        assert_ne!(
            key_of(&batches[1]),
            key_of(&first),
            "{case}: a new request, not the retry"
        );
    }
}

/// A Ready check saved with another change goes in the one batch as any
/// change does. Prefrontal refuses it as must_be_alone, in its own words,
/// and both changes stay staged; nothing is sent again.
#[test]
fn a_ready_check_batched_with_another_change_is_refused_and_kept() {
    let (mut rt, _, calls, _) = save_window(unlisted(), in_turn(&["flow_change_must_be_alone"]));
    check_ready(&mut rt);
    show_tab(&mut rt, Tab::Tools);
    press_row(&mut rt, &control_key(&shell(), "check"));
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    press(&mut rt, SAVE);
    let alone = says(&Refused::FlowAlone);
    wait_for(&mut rt, "the refusal", |rt| {
        note(rt).as_deref() == Some(alone.as_str())
    });
    settle(&mut rt, 30);
    let batches = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(batches.len(), 1);
    assert_eq!(
        batches[0]["changes"],
        json!([
            {"kind": "capability", "id": "shell.exec/v1", "checked": false},
            {"kind": "flow", "id": READY, "checked": true},
        ])
    );
    assert_eq!(batches[0]["expectedRevision"], json!(READ_AT));
    assert!(page_open(&rt));
    let (changes, revision) = draft_now(&rt);
    assert_eq!((changes.len(), revision), (2, READ_AT), "both stay staged");
    show_tab(&mut rt, Tab::Flows);
    let (section, kind) = row_of(&rt, READY).expect("the Ready row");
    assert_eq!(section, Section::Ready);
    assert!(kind.row.changed && kind.row.check == Check::On);
}

/// A Ready check with only a plugin switched beside it: one press sends a
/// batch of the one flow change, and the plugin's grant as its own call.
/// Each call's answer stands on its own. The batch not confirmed yet and
/// the grant given: the page stays open on the prompt, and only the
/// plugins are read again. The batch applied and the plugin's check
/// declined: the page stays open on the plugin's refusal, and the
/// configuration is read again.
#[test]
fn a_ready_check_with_a_plugin_switch_sends_a_one_entry_batch() {
    let declines: Value = serde_json::from_str(DECLINES).expect("the pinned refusals read");
    let cases = [
        ("flow_change_unconfirmed", None),
        (
            "flow_change_applied",
            Some(declines["operator_declined"].clone()),
        ),
    ];
    for (outcome, declined) in cases {
        let (mut rt, id, calls, stand) = save_window(unlisted(), in_turn(&[outcome]));
        if let Some(declined) = declined.clone() {
            stand.borrow_mut().switch = declined;
        }
        show_tab(&mut rt, Tab::Abilities);
        wait_for(&mut rt, "the plugins", |rt| {
            rect_of(rt, &plugin_key(DRIVE, "check")).is_some()
        });
        let drive = plugin_key(DRIVE, "check");
        rt.update(move |_, tx| crate::ui::focus(tx, drive));
        settle(&mut rt, 3);
        rt.key(KeyEvent::from(Key::Text(" ".into())));
        settle(&mut rt, 3);
        show_tab(&mut rt, Tab::Flows);
        check_ready(&mut rt);
        wait_for(&mut rt, "two changes", |rt| {
            note(rt).as_deref() == Some("2 changes")
        });
        let reads = sent(&calls, Op::CoreAgentConfiguration).len();
        let lists = sent(&calls, Op::PluginAccessList).len();
        crate::gate::take_authorized();
        press(&mut rt, SAVE);
        let batches = sent(&calls, Op::CoreAgentConfigure);
        assert_eq!(batches.len(), 1, "{outcome}");
        assert_eq!(
            batches[0]["changes"],
            ready_change(),
            "{outcome}: one entry"
        );
        assert_eq!(
            sent(&calls, Op::PluginAccessGrant),
            [json!({"agent_id": id, "package": DRIVE})],
            "{outcome}"
        );
        let authorized = crate::gate::take_authorized();
        assert_eq!(
            authorized.len(),
            1,
            "{outcome}: one press, one authorization"
        );
        let named: Value = serde_json::from_str(&authorized[0].choice).unwrap();
        assert_eq!(named[0]["method"], "agent.configure", "{outcome}");
        assert_eq!(named[1]["method"], "plugin_access.grant", "{outcome}");
        if declined.is_some() {
            show_tab(&mut rt, Tab::Abilities);
            wait_for(&mut rt, "the plugin's refusal", |rt| {
                crate::dialog::details::tests::text(
                    rt,
                    "Verifying it\u{2019}s you didn\u{2019}t complete, so plugin-drive stays off.",
                )
            });
            wait_for(&mut rt, "the configuration read again", |_| {
                sent(&calls, Op::CoreAgentConfiguration).len() > reads
            });
        } else {
            let waiting = says(&Refused::FlowUnconfirmed);
            wait_for(&mut rt, "the prompt to press again", |rt| {
                note(rt).as_deref() == Some(waiting.as_str())
            });
            wait_for(&mut rt, "the plugins read again", |_| {
                sent(&calls, Op::PluginAccessList).len() > lists
            });
            settle(&mut rt, 10);
            assert_eq!(
                sent(&calls, Op::CoreAgentConfiguration).len(),
                reads,
                "{outcome}: nothing confirmed to read"
            );
        }
        assert!(page_open(&rt), "{outcome}: the page stays open");
    }
}

/// A flow the configuration lists (`phone-template`, among the other
/// choices) checked together with a capability saves as one batch.
#[test]
fn a_listed_flow_batched_with_a_capability_saves() {
    let (mut rt, id, calls, _) = save_window(unlisted(), in_turn(&["configure"]));
    let phone = control_key(&Item::flow("phone-template"), "check");
    bring(&mut rt, "persona-config-flows-kind-phone-template".into());
    press(&mut rt, &phone);
    show_tab(&mut rt, Tab::Tools);
    press_row(&mut rt, &control_key(&shell(), "check"));
    wait_for(&mut rt, "two changes", |rt| {
        note(rt).as_deref() == Some("2 changes")
    });
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", details_again);
    let batches = sent(&calls, Op::CoreAgentConfigure);
    assert_eq!(batches.len(), 1);
    assert_eq!(batches[0]["agentId"], json!(id));
    let named: Vec<(String, String, bool)> = batches[0]["changes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|change| {
            (
                change["kind"].as_str().unwrap().to_owned(),
                change["id"].as_str().unwrap().to_owned(),
                change["checked"].as_bool().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        named,
        [
            ("capability".into(), "shell.exec/v1".into(), false),
            ("flow".into(), "phone-template".into(), true),
        ]
    );
}

/// A check press drawn before another tab was shown, or before another page
/// covered this one, changes no draft; in a window a script drives, Save
/// asks the gate, which lets nothing through, and nothing is sent.
#[test]
fn stale_presses_and_a_look_only_window_change_and_send_nothing() {
    let (mut rt, _, calls, _) = save_window(unlisted(), in_turn(&[]));
    let ready = Item::flow(READY);
    let item = ready.clone();
    rt.update(move |s, tx| {
        pick_tab(s, Tab::Tools, tx);
        toggle(s, &item, tx);
    });
    settle(&mut rt, 2);
    assert!(draft_now(&rt).0.is_empty(), "a press after another tab");
    show_tab(&mut rt, Tab::Flows);
    let item = ready.clone();
    rt.update(move |s, tx| {
        let read = opened(s, crate::state::FIRST)
            .and_then(|page| page.draft.as_ref())
            .map(|draft| draft.read().clone())
            .unwrap();
        cover(s, Opened::preview("Preview", None, read), SAVE, tx);
        toggle(s, &item, tx);
    });
    settle(&mut rt, 2);
    rt.update(crate::dialog::close);
    settle(&mut rt, 3);
    assert!(
        draft_now(&rt).0.is_empty(),
        "a press after another page covered it"
    );
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    check_ready(&mut rt);
    crate::gate::take_attempted();
    press(&mut rt, SAVE);
    settle(&mut rt, 10);
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
    assert_eq!(
        crate::gate::take_attempted().len(),
        1,
        "Save asked the gate"
    );
    assert!(crate::gate::take_authorized().is_empty());
    ready_staged(&rt, "look-only");
}
