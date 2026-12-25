//! The details no longer list an Alfonso's flows. The Flows tab of what it
//! is made of does, opened from the details' Made of row as before. These
//! tests check that the details draw no Flows row, read no flows and still
//! lead to that tab. The tab's own tests cover what the details' row used
//! to show and do: the flows in order with their words, a persona flow's
//! Turn off and Turn on, opening a flow in the Flows place, the keyboard
//! (`dialog::persona_config::tests::{flows, flow_switches}`), and reading
//! the Alfonso's flows once (`source::flow_reads::made_of_tests`).

use alfonso_core::panes::persona_config::{Tab, copies::active_title};
use rune::ElementInfo;

use super::super::archive;
use super::{
    App, Calls, Key, MADE_OF, Op, RENAME, RETIRE, Runtime, element, key, press, sent, show, text,
};
use crate::dialog::persona_config::{flow_scenes, flows_shown, tab_key};
use crate::screen_tests::{rect_of, settle, window_of};

/// The start of every key the details' Flows row drew: the row itself, each
/// flow's line and switch, and the words in its place for an Alfonso on
/// another computer.
const FLOW_KEYS: &str = "details-flow";

/// What the Flows row was called, beside its lines.
const FLOWS_LABEL: &str = "Flows";

/// The reads the details' Flows row made, Basal's overview of the
/// Alfonso's flows, Agent Coordination's persona flow list and Basal's
/// templates, and the watch that keeps that overview fresh.
const FLOW_READS: [Op; 4] = [
    Op::BasalFlowOverview,
    Op::BasalFlowOverviewWatch,
    Op::CorePersonaFlowsList,
    Op::BasalFlowTemplates,
];

fn until(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..120 {
        if ready(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("waited in vain for {what}");
}

/// Everything drawn inside the open dialog's rows.
fn in_dialog(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let content = element(rt, |e| e.key.as_deref() == Some("dialog-content"))
        .expect("the dialog's rows are drawn");
    let inside = format!("{}/", content.path);
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.starts_with(&inside))
        .collect()
}

/// Fails when anything of the old Flows row is drawn: a key it drew, or its
/// label among the dialog's rows.
fn no_flows_row(rt: &Runtime<App>, what: &str) {
    let keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter_map(|e| e.key)
        .filter(|key| key.starts_with(FLOW_KEYS))
        .collect();
    assert!(keys.is_empty(), "{what}: the details drew {keys:?}");
    assert!(
        !in_dialog(rt)
            .iter()
            .any(|e| e.text.as_deref() == Some(FLOWS_LABEL)
                || e.label.as_deref() == Some(FLOWS_LABEL)),
        "{what}: the details' rows say {FLOWS_LABEL:?}"
    );
}

/// The details of the window's Alfonso, open, while the app already holds
/// that Alfonso's flows, its persona's list and Basal's templates, as it
/// does once the Flows place or a Made of page has read them. The old row
/// would have drawn a line for each of those flows.
fn details_over_held_flows() -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = super::window();
    let agent = id.clone();
    rt.update(move |s, _| flow_scenes::hold_reads(s, &agent, 0));
    show(&mut rt, &id);
    until(&mut rt, "the Made of row", |rt| {
        rect_of(rt, MADE_OF).is_some()
    });
    settle(&mut rt, 6);
    (rt, id, calls)
}

#[test]
fn details_draw_no_flows_row_and_read_no_flows() {
    let (rt, _, calls) = details_over_held_flows();
    assert!(
        !sent(&calls, Op::CoreAgentConfiguration).is_empty(),
        "the details made their reads"
    );
    for read in FLOW_READS {
        assert!(
            sent(&calls, read).is_empty(),
            "the details read {}",
            read.name()
        );
    }
    assert!(
        !rt.state.data.flows.templates_reading,
        "no templates read is on its way for the details"
    );
    no_flows_row(&rt, "a Fonso on this computer");
}

#[test]
fn details_rows_take_the_keyboard_past_no_flow() {
    let (mut rt, _, _) = details_over_held_flows();
    rt.update(|_, tx| tx.focus(RENAME, true));
    settle(&mut rt, 3);
    let mut walked: Vec<String> = vec![RENAME.to_owned()];
    for _ in 0..40 {
        key(&mut rt, Key::Down);
        let focused = element(&rt, |e| e.focused)
            .and_then(|e| e.key)
            .expect("a row's control has the keyboard");
        if walked.last() == Some(&focused) {
            break;
        }
        walked.push(focused);
    }
    for stop in [MADE_OF, archive::ROW, RETIRE] {
        assert!(
            walked.iter().any(|key| key == stop),
            "↓ never reached {stop}: {walked:?}"
        );
    }
    assert!(
        !walked.iter().any(|key| key.starts_with(FLOW_KEYS)),
        "↓ stopped on a flow: {walked:?}"
    );
}

/// For an Alfonso a paired computer holds, the row said the pairing
/// doesn't share that computer's flows, with "Change these on …" in its
/// button's place. Neither shows now.
#[test]
fn details_of_an_alfonso_elsewhere_draw_no_flows_placeholder() {
    for name in ["details-elsewhere", "details-elsewhere-long"] {
        let show = crate::scene_table::picture_scenes()
            .iter()
            .find(|(scene, _)| *scene == name)
            .unwrap_or_else(|| panic!("no scene {name}"))
            .1;
        let mut rt = window_of((1440., 900.));
        rt.update(|s, _| show(s));
        settle(&mut rt, 8);
        no_flows_row(&rt, name);
    }
}

/// The details' Flows scenes are gone. Made of's Flows tab scenes draw an
/// Alfonso's flows at rest, a disclosure open, the groups closed, a refused
/// switch and long names in their place.
#[test]
fn the_flows_scenes_are_made_of_scenes_now() {
    let names: Vec<&str> = crate::scene_table::picture_scenes()
        .iter()
        .map(|(name, _)| *name)
        .collect();
    for gone in [
        "details-flows-rest",
        "details-flows-off",
        "details-flows-many",
        "details-flows-none",
        "details-flows-long",
    ] {
        assert!(!names.contains(&gone), "{gone} is still a scene");
    }
    for kept in [
        "persona-config-flows-copies",
        "persona-config-flows-opened",
        "persona-config-flows-collapsed",
        "persona-config-flows-switch-refused",
        "persona-config-long-flows",
    ] {
        assert_eq!(
            names.iter().filter(|name| **name == kept).count(),
            1,
            "{kept}"
        );
    }
}

/// The Made of row still opens what the Alfonso is made of, whose Flows tab
/// lists the Alfonso's flows the details no longer do. None of its reads
/// go through the details.
#[test]
fn the_made_of_row_opens_the_page_whose_flows_tab_lists_the_alfonsos_flows() {
    let (mut rt, id, calls) = details_over_held_flows();
    let name = rt
        .state
        .agent(&id)
        .expect("the window's Fonso")
        .name
        .clone();
    press(&mut rt, MADE_OF);
    until(&mut rt, "the page's tabs", |rt| {
        rect_of(rt, &tab_key(Tab::Flows)).is_some()
    });
    press(&mut rt, &tab_key(Tab::Flows));
    until(&mut rt, "the Flows tab's list", |rt| {
        flows_shown(&rt.state, crate::state::FIRST) == Some(id.as_str())
            && text(rt, &active_title(&name))
    });
    for read in FLOW_READS {
        assert!(
            sent(&calls, read).is_empty(),
            "the details read {}",
            read.name()
        );
    }
}
