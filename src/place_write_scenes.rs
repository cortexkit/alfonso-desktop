//! Read-only pictures of the write controls, replayed from pinned replies.

use std::time::Instant;

use alfonso_core::panes::quotas::AccountId;
use alfonso_core::wire::flows;
use alfonso_core::wire::saved_reset::{self, Target};
use subc_client_rs::CallError;

use crate::dialog::{Dialog, usage_account::Opened};
use crate::panes::flows::scenes::{BOARD_HYGIENE, board_hygiene};
use crate::state::App;
use crate::views::Component;

const FLOW: &str = "flow-phone-owned";
const LONG: &str = "AVeryLongNameWithNoBreaksForCheckingWhatStaysVisibleWhenThePaneRunsOutOfRoomAndTheNameHasToGiveWay";

fn flow(s: &mut App) {
    crate::live_flows_readings(s);
    crate::pane_alone(s, Component::FlowDetails);
}

pub(crate) fn readied(s: &mut App) {
    flow(s);
    s.data.flows.armed = Some((FLOW.into(), Instant::now()));
}

pub(crate) fn uninstalling(s: &mut App) {
    flow(s);
    s.data.flows.begin_uninstall(FLOW);
}

pub(crate) fn uninstall_failed(s: &mut App) {
    flow(s);
    let answer =
        include_bytes!("../fixtures/flows-phone-v1/refusal-uninstall-managed-by-core.json");
    let reply: serde_json::Value = serde_json::from_slice(answer).expect("pinned uninstall reply");
    let refusal = serde_json::from_value(reply["error"].clone()).expect("pinned uninstall refusal");
    s.data.flows.apply_uninstall(
        FLOW,
        flows::uninstall_outcome(Err(CallError::Module(refusal))),
    );
}

pub(crate) fn flow_long(s: &mut App) {
    flow(s);
    let row = s
        .data
        .flows
        .lists
        .get_mut(&None)
        .unwrap()
        .as_mut()
        .unwrap()
        .flows
        .iter_mut()
        .find(|flow| flow.id == FLOW)
        .unwrap();
    row.title = LONG.repeat(3);
    let purpose = format!(
        "An automation with a long title and a long reason: {}",
        LONG.repeat(2)
    );
    row.purpose = purpose.clone();
    if let Some(Ok(details)) = s.data.flows.details.get_mut(FLOW) {
        details.flow.purpose = purpose;
    }
    let refusal = serde_json::from_value(serde_json::json!({
        "code": "unknown_code", "message": LONG.repeat(3)
    }))
    .expect("a written refusal");
    s.data.flows.apply_uninstall(
        FLOW,
        flows::uninstall_outcome(Err(CallError::Module(refusal))),
    );
}

fn toggle_flow(s: &mut App, paused: bool, allowed: flows::AllowedActions) {
    board_hygiene(s);
    crate::pane_alone(s, Component::FlowDetails);
    let update = |row: &mut flows::Flow| {
        row.state = if paused { "disabled" } else { "enabled" }.into();
        row.disabled = paused.then(|| (Some("operator".into()), None));
        row.allowed_actions = Some(allowed);
    };
    let row = s
        .data
        .flows
        .lists
        .get_mut(&None)
        .unwrap()
        .as_mut()
        .unwrap()
        .flows
        .iter_mut()
        .find(|row| row.id == BOARD_HYGIENE)
        .unwrap();
    update(row);
    if let Some(Ok(details)) = s.data.flows.details.get_mut(BOARD_HYGIENE) {
        update(&mut details.flow);
        // Keep the action in sight without filling the pane with run history.
        details.runs.truncate(1);
    }
    crate::status_focus(s, |kind| kind == Component::FlowDetails);
}

pub(crate) fn running(s: &mut App) {
    toggle_flow(
        s,
        false,
        flows::AllowedActions {
            pause: true,
            resume: false,
            uninstall: true,
        },
    );
}

pub(crate) fn paused(s: &mut App) {
    toggle_flow(
        s,
        true,
        flows::AllowedActions {
            pause: false,
            resume: true,
            uninstall: true,
        },
    );
}

pub(crate) fn resuming(s: &mut App) {
    paused(s);
    // Show an outstanding press without authorizing or sending anything.
    let _ = s
        .data
        .flows
        .begin_toggle(BOARD_HYGIENE.into(), None, flows::Toggle::Resume);
}

pub(crate) fn neither(s: &mut App) {
    toggle_flow(s, false, flows::AllowedActions::default());
}

pub(crate) fn narrow(s: &mut App) {
    use crate::views::{Axis, Child, Extent, Node};
    running(s);
    let row = s
        .data
        .flows
        .lists
        .get_mut(&None)
        .unwrap()
        .as_mut()
        .unwrap()
        .flows
        .iter_mut()
        .find(|row| row.id == BOARD_HYGIENE)
        .unwrap();
    row.title = LONG.into();
    if let Some(Ok(details)) = s.data.flows.details.get_mut(BOARD_HYGIENE) {
        // Keep the actions in the picture at the minimum window height.
        details.explanation = None;
        details.ops.clear();
        details.sinks.clear();
        details.installs.clear();
        details.runs.clear();
    }
    let root = s.windows.scene().view.root.clone();
    s.set_shown_root(Node::Split {
        axis: Axis::Row,
        children: vec![Child {
            node: root,
            size: Extent::Px(240. + 2. * crate::shell::PANE_INSET),
        }],
    });
}

fn reset(s: &mut App) -> Target {
    crate::live_quotas_scene(s);
    let target = Target {
        provider: "codex".into(),
        account: "synthetic-codex-id".into(),
        person: None,
        kind: None,
    };
    let id = AccountId::named(&target.provider, &target.account);
    s.open_dialog(
        s.windows.first_id(),
        Dialog::UsageAccount(Box::new(Opened::for_scene(2, id))),
    );
    target
}

pub(crate) fn held(s: &mut App) {
    let target = reset(s);
    // The picture shows progress without registering a hold at the input gate.
    s.panes.quotas.preview = Some((target, 0.55));
}

pub(crate) fn resetting(s: &mut App) {
    let target = reset(s);
    s.data.saved_resets.start(target.key());
}

pub(crate) fn settled(s: &mut App) {
    let target = reset(s);
    let answer = include_bytes!("../fixtures/quota-wire-v2/success-reset.json");
    let outcome = saved_reset::outcome(&target, Ok(answer.to_vec()), s.model.now, s.zone());
    s.data.saved_resets.settle(target.key(), "", outcome, None);
}

pub(crate) fn reset_failed(s: &mut App) {
    let target = reset(s);
    let answer = include_bytes!("../fixtures/quota-wire-v2/error-provider_refused.json");
    let refusal = serde_json::from_slice(answer).expect("pinned reset refusal");
    let outcome = saved_reset::outcome(
        &target,
        Err(CallError::Module(refusal)),
        s.model.now,
        s.zone(),
    );
    s.data.saved_resets.settle(target.key(), "", outcome, None);
}

pub(crate) fn quota_long(s: &mut App) {
    let target = reset(s);
    if let Some(entry) = s
        .data
        .quotas
        .entries
        .iter_mut()
        .find(|row| row.account.as_deref() == Some(&target.account))
    {
        if let Some(info) = &mut entry.account_info {
            info.email = Some(format!("{}@example.invalid", LONG.repeat(2)));
        } else {
            entry.account = Some(LONG.repeat(2));
        }
        let target = Target {
            account: entry.account.clone().unwrap(),
            ..target
        };
        s.data.saved_resets.fail(
            target.key(),
            format!("OpenAI refused the reset: {}", LONG.repeat(3)),
        );
    }
}
