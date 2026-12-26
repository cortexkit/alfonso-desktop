//! The Place row of a head's details: the tree from the person down through
//! the heads above it to the Alfonsos that report to it, its Open and "+ N"
//! by keyboard as by pointer, and Change…, which sends Prefrontal's change of
//! whom it reports to once, through the input gate.

use rune::Key;

use super::super::place as tree;
use super::*;
use crate::panes::projects::{SampleHead, place_heads};

/// One case of Prefrontal's tagged `agent.set_supervisor` samples.
pub(super) fn supervisor_sample(name: &str) -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/agent-supervisor-app-v1/samples.json"
    ))
    .expect("the pinned samples");
    samples[name].clone()
}

/// Sample Alfonsos other than the window's own, by id and name, for the
/// heads around it.
fn others(rt: &Runtime<App>, id: &str, count: usize) -> Vec<(String, String)> {
    let others: Vec<_> = rt
        .state
        .model
        .agents
        .iter()
        .filter(|agent| agent.id != id)
        .take(count)
        .map(|agent| (agent.id.clone(), agent.name.clone()))
        .collect();
    assert_eq!(others.len(), count, "the sample fleet has enough Fonsos");
    others
}

/// Puts the window's Alfonso, a workspace head of Bakehouse, under `above`,
/// with the heads of two projects under it and, with `more`, a workspace
/// head with a report of its own. Returns the others by role.
fn tree(rt: &mut Runtime<App>, id: &str, above: bool, more: bool) -> Vec<(String, String)> {
    let others = others(rt, id, 5);
    let me = rt.state.agent(id).unwrap().name.clone();
    let mut heads = Vec::new();
    let (juno, celia, alma, mira, motor) =
        (&others[0], &others[1], &others[2], &others[3], &others[4]);
    if above {
        heads.push(SampleHead::workspace(&juno.0, &juno.1, None));
    }
    heads.extend([
        SampleHead::workspace(id, &me, above.then_some(juno.0.as_str())),
        SampleHead::project(&celia.0, &celia.1, ("home-energy", "home-energy"), id),
        SampleHead::project(&alma.0, &alma.1, ("prefrontal", "prefrontal"), id),
    ]);
    if more {
        heads.extend([
            SampleHead::workspace(&mira.0, &mira.1, Some(id)),
            SampleHead::project(&motor.0, &motor.1, ("motor", "motor"), &mira.0),
        ]);
    }
    rt.update(move |s, _| place_heads(s, ("bakehouse", "Bakehouse"), &heads));
    settle(rt, 2);
    others
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting)
        .and_then(|e| e.key)
}

#[test]
fn a_heads_place_runs_from_you_down_to_its_reports_and_open_shows_a_heads_page() {
    let (mut rt, id, _) = window();
    let others = tree(&mut rt, &id, true, false);
    let (juno, celia, alma) = (&others[0], &others[1], &others[2]);
    show(&mut rt, &id);
    assert!(element(&rt, |e| e.key.as_deref() == Some("details-place-row")).is_some());
    for words in [
        "You",
        juno.1.as_str(),
        "Workspace head of Bakehouse",
        "This Fonso · Workspace head of Bakehouse",
        "Head of home-energy",
        "Head of prefrontal",
    ] {
        assert!(text(&rt, words), "{words} is shown");
    }
    // The tree's controls, top down: Open on the head above, Change… beside
    // it, then each report's Open. Change… can act: the person is another
    // place to put it.
    let change = element(&rt, |e| e.key.as_deref() == Some(tree::CHANGE)).expect("Change…");
    assert!(change.focusable);
    assert!(element(&rt, |e| e.key.as_deref() == Some("details-reports-row")).is_none());

    // The tree ends About: ↓ from Open beside the project reaches each of
    // them in turn.
    rt.update(|_, tx| tx.focus(super::super::window::PROJECT, true));
    settle(&mut rt, 2);
    let mut reached = Vec::new();
    for _ in 0..4 {
        key(&mut rt, Key::Down);
        reached.extend(focused(&rt));
    }
    // The project heads under it come by name.
    let (first, second) = if alma.1.to_lowercase() < celia.1.to_lowercase() {
        (alma, celia)
    } else {
        (celia, alma)
    };
    assert_eq!(
        reached,
        [
            tree::open_key(&juno.0),
            tree::CHANGE.to_owned(),
            tree::open_key(&first.0),
            tree::open_key(&second.0),
        ]
    );

    // Return on Open shows Juno's page in place of the dialog.
    rt.update(|_, tx| tx.focus(tree::open_key(&juno.0), true));
    settle(&mut rt, 2);
    key(&mut rt, Key::Enter);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
    assert_eq!(rt.state.windows.first().focus.as_str(), juno.0);
}

#[test]
fn a_report_with_reports_of_its_own_opens_its_details_with_plus_n_and_back_returns() {
    let (mut rt, id, _) = window();
    let others = tree(&mut rt, &id, false, true);
    let mira = &others[3];
    show(&mut rt, &id);
    // At the top, the line above it is the person's, which has Change….
    assert!(text(&rt, "You"));
    assert!(element(&rt, |e| e.key.as_deref() == Some(tree::CHANGE)).is_some());
    assert!(text(&rt, "+ 1"), "Mira has a report of her own");

    press(&mut rt, &tree::more_key(&mira.0));
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).map(Opened::agent),
        Some(mira.0.as_str()),
        "+ 1 opens Mira's details in place of these"
    );
    assert!(text(&rt, "This Fonso · Workspace head of Bakehouse"));

    // The step back returns to the details it came from.
    for _ in 0..20 {
        if rt.state.can_go(crate::state::FIRST, false) {
            break;
        }
        rt.frame(0.05);
    }
    rt.update(|s, tx| s.go(false, tx));
    settle(&mut rt, 4);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).map(Opened::agent),
        Some(id.as_str())
    );
}

/// The menu row that holds the keyboard, by its spoken label.
fn highlighted(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused && !e.exiting && e.role.starts_with("menuitem"))
        .and_then(|e| e.label)
}

fn menu_rows(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.role.starts_with("menuitem"))
        .filter_map(|e| e.label)
        .collect()
}

/// Opens Change…'s menu from the keyboard and picks `label` with the arrows
/// and Return.
fn pick(rt: &mut Runtime<App>, label: &str) {
    rt.update(|_, tx| tx.focus(tree::CHANGE, true));
    settle(rt, 2);
    key(rt, Key::Enter);
    for _ in 0..6 {
        if highlighted(rt).as_deref() == Some(label) {
            break;
        }
        key(rt, Key::Down);
    }
    assert_eq!(
        highlighted(rt).as_deref(),
        Some(label),
        "the arrows reach {label}"
    );
    key(rt, Key::Enter);
}

/// Change… offers the person and the workspace's other heads. One press on a
/// choice sends exactly Prefrontal's change, once; while Prefrontal waits for
/// this computer's check the row says to confirm, and a declined check says
/// nothing changed. Nothing goes again by itself; the next try is a new
/// change under a new key.
#[test]
fn change_on_place_sends_the_change_once_and_says_how_it_ended() {
    let (mut rt, id, calls) = window();
    let others = tree(&mut rt, &id, true, false);
    let (juno, leo) = (others[0].clone(), others[3].clone());
    let top = SampleHead::workspace(&leo.0, &leo.1, None);
    rt.update(move |s, _| place_heads(s, ("bakehouse", "Bakehouse"), &[top]));
    settle(&mut rt, 2);
    show(&mut rt, &id);

    rt.update(|_, tx| tx.focus(tree::CHANGE, true));
    settle(&mut rt, 2);
    key(&mut rt, Key::Enter);
    let mut heads = vec![juno.1.clone(), leo.1.clone()];
    heads.sort_by_key(|name| name.to_lowercase());
    assert_eq!(menu_rows(&rt), [vec!["You".to_owned()], heads].concat());
    assert_eq!(
        highlighted(&rt).as_deref(),
        Some(juno.1.as_str()),
        "on the head it reports to now"
    );
    key(&mut rt, Key::Escape);
    assert!(sent(&calls, Op::CoreAgentSetSupervisor).is_empty());

    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    crate::gate::take_authorized();
    pick(&mut rt, &leo.1);
    let first = sent(&calls, Op::CoreAgentSetSupervisor);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["agent_id"], json!(id));
    assert_eq!(first[0]["supervisor_agent_id"], json!(leo.0));
    assert!(
        first[0]["request_key"]
            .as_str()
            .is_some_and(|key| !key.is_empty())
    );
    // The input gate let through exactly the change that went, once.
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, "agent.set_supervisor");
    let body: Value = serde_json::from_str(&authorized[0].choice).unwrap();
    assert_eq!(body["params"], first[0], "the press authorised what went");
    assert!(text(&rt, "Verify it\u{2019}s you to continue."));
    let change = element(&rt, |e| e.key.as_deref() == Some(tree::CHANGE)).unwrap();
    assert!(!change.focusable, "one change at a time");

    rt.update(|s, _| {
        let mut replies = s.data.agent_dialogs.held_details_replies.take().unwrap();
        s.data.agent_dialogs.replies.append(&mut replies);
    });
    settle(&mut rt, 4);
    assert!(text(
        &rt,
        "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed."
    ));
    for _ in 0..40 {
        rt.frame(0.05);
    }
    assert_eq!(
        sent(&calls, Op::CoreAgentSetSupervisor).len(),
        1,
        "nothing went again"
    );

    // The person tries again: a new change, under a new key, which passes.
    pick(&mut rt, "You");
    let both = sent(&calls, Op::CoreAgentSetSupervisor);
    assert_eq!(both.len(), 2);
    assert_eq!(both[1]["supervisor_agent_id"], Value::Null);
    assert_ne!(both[1]["request_key"], both[0]["request_key"]);
    assert!(!text(
        &rt,
        "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed."
    ));

    // A window drawn for a picture sends nothing.
    let (mut rt, id, calls) = window();
    tree(&mut rt, &id, true, false);
    show(&mut rt, &id);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    pick(&mut rt, "You");
    assert!(sent(&calls, Op::CoreAgentSetSupervisor).is_empty());
}
