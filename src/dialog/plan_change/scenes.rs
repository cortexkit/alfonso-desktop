//! Pictures of a newer plan waiting for an Alfonso: the mark in the message box
//! and the Alfonso pane, what changed, the same while a turn runs, after Apply
//! now answered, and with the button that applies the plan at the next context
//! reduction, before and once it is set. The pending changes are laid over the
//! pinned `runner_head.pending_changes` sample; nothing is read or sent.

use alfonso_core::model::AgentState;
use alfonso_core::panes::plan_change::{self as rules, Apply, Rows};
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::plan_change::{self as wire, Applies, Waiting};
use rune::Tx;
use serde_json::json;

use super::{Opened, Read};
use crate::dialog::Dialog;
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("plan-change-mark", |s| show(s, Scene::Mark)),
    ("plan-change-mark-narrow", |s| plan_composer(s, 202.)),
    ("plan-change-opened", |s| show(s, Scene::Opened)),
    ("plan-change-working", |s| show(s, Scene::Working)),
    ("plan-change-applied", |s| show(s, Scene::Applied)),
    ("plan-change-long", |s| show(s, Scene::Long)),
    ("plan-change-narrow", |s| show(s, Scene::Opened)),
    ("plan-change-next-view", |s| show(s, Scene::NextView)),
    ("plan-change-next-view-set", |s| show(s, Scene::NextViewSet)),
    ("plan-change-next-view-long", |s| {
        show(s, Scene::NextViewLong)
    }),
];

pub(super) fn plan_composer(s: &mut App, pane_width: f32) {
    use crate::chat::scenes::{ModelLine, model_line_at};
    s.windows.scene_mut().gate.look_only();
    let Some(id) = model_line_at(s, ModelLine::Long, pane_width) else {
        return;
    };
    if pane_width < 320. {
        use alfonso_core::views::{Child, Component, Extent, Node};
        // A chat's ordinary minimum keeps a single split much wider. A
        // crowded page scales its panes down together, as a real window does.
        if let Node::Split { axis, mut children } = s.windows.scene().view.root.clone() {
            for (id, component) in [
                (4, Component::Asks),
                (5, Component::Needs),
                (6, Component::Timeline),
            ] {
                children.push(Child {
                    node: Node::Pane {
                        id,
                        component,
                        tabs: Vec::new(),
                        chat_detail: None,
                    },
                    size: Extent::Fr(1.),
                });
            }
            s.set_shown_root(Node::Split { axis, children });
        }
    }
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.plan = Some(Waiting {
            pending_generation: Some(1),
            apply_mode: None,
            pending: 3,
            since_ms: None,
            applies: Some(Applies::Rebuild),
            model_change: Some(false),
            internal_only: None,
        });
    }
}

const SAMPLE: &str =
    include_str!("../../../fixtures/runner-head-flush-v1/pending-tools-and-text.json");

/// Twenty-three minutes before the scene's noon: "Waiting since 11:37".
const WAITING: i64 = 23 * 60_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Mark,
    Opened,
    Working,
    Applied,
    Long,
    /// The runner can apply the plan at its next context reduction, so that
    /// button stands beside Apply now.
    NextView,
    /// The plan is set to apply at the next context reduction.
    NextViewSet,
    /// [`Scene::NextView`] with the long names.
    NextViewLong,
}

/// A made-up instruction change, as Prefrontal's unified diff: three
/// lines of the persona, with twelve unchanged between its two parts.
const PERSONA: &str = "--- applied\n+++ pending\n@@ -1,3 +1,4 @@\n ## Talking to customers\n \
`note` returns at once, so you answer between any two orders and keep working.\n\
-- Your text beside an order is a working note. Keep it short, and never repeat a `note` there.\n\
+- Your text beside an order is a working note the customer may never see. Keep it short.\n\
+- Anything the customer should read, a price or a pickup time included, goes in a `note`, never there.\n\
@@ -16,1 +17,1 @@\n\
-- When all orders went out, end the day with `closed`: put no working note before it.\n\
+- When all orders went out, end the day with exactly `closed`, with nothing before or after it.\n";

const MEMORY: &str = "--- applied\n+++ pending\n@@ -4,1 +4,1 @@\n\
-Keep notes short.\n+Keep notes short, and date them.\n";

fn names(long: bool) -> ModuleNames {
    let persona = if long {
        "APersonaWhoseNameRunsOnWithoutAnySpaceToBreakAt".repeat(2)
    } else {
        "Persona \u{b7} Shop helper".into()
    };
    serde_json::from_value(json!({"op": "catalog.list", "generation": 1, "modules": [
        {"module_id": "aft", "display_name": "Abel", "roles": [], "control_ops": []},
        {"module_id": "prefrontal", "display_name": "Prefrontal", "roles": [], "control_ops": []},
        {"module_id": "alfonso-say", "display_name": persona, "roles": [], "control_ops": []},
        {"module_id": "magic-context", "display_name": "Magic Context", "roles": [], "control_ops": []},
    ]}))
    .map(|catalog| ModuleNames::from_catalog(&catalog))
    .expect("the scene's module names")
}

/// Shows `agent`'s Alfonso pane over its chat, the two places the mark
/// shows, with the rail folded.
pub(crate) fn pane_and_chat(s: &mut App, agent: &str) {
    use alfonso_core::views::{Component, Extent, Node, column};
    s.show_alone(agent.to_owned());
    let window = s.windows.first_id();
    let page = s.view_of(window).id.clone();
    s.edit_page(window, &page, false, |page| {
        page.edit_root(|root| {
            *root = Node::Group {
                id: 1,
                agent: agent.to_owned(),
                root: Box::new(column(vec![
                    (Node::pane(3, Component::Alfonso), Extent::Px(150.)),
                    (Node::pane(2, Component::Chat), Extent::Fr(1.)),
                ])),
            };
        });
        Some(())
    });
}

fn show(s: &mut App, scene: Scene) {
    s.windows.scene_mut().gate.look_only();
    let id = crate::dialog::agent_scenes::agent(s, true);
    pane_and_chat(s, &id);
    let now = s.model.now;
    let since = now - WAITING;
    let long = matches!(scene, Scene::Long | Scene::NextViewLong);
    let next_view = matches!(
        scene,
        Scene::NextView | Scene::NextViewSet | Scene::NextViewLong
    );
    s.data.apply_module_names(names(long));
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == id) {
        agent.state = if scene == Scene::Working {
            AgentState::Working
        } else {
            AgentState::Idle
        };
        agent.plan = Some(Waiting {
            pending_generation: Some(1),
            apply_mode: (scene == Scene::NextViewSet).then_some(wire::ApplyMode::NextView),
            pending: 3,
            since_ms: Some(since),
            applies: Some(Applies::Rebuild),
            model_change: Some(false),
            internal_only: None,
        });
        if long {
            agent.name = "ExtraordinarilyLongAlfonsoNameWithNoSpaces".repeat(2);
        }
    }
    if scene == Scene::Mark {
        return;
    }
    super::open(s, &id, &mut Tx::default());
    let mut reply = serde_json::from_str::<serde_json::Value>(SAMPLE)
        .expect("the pinned sample reads")["reply"]
        .clone();
    let tool = if long {
        "a_tool_whose_name_runs_on_and_on_without_a_break".repeat(2)
    } else {
        "bash".into()
    };
    reply["since_ms"] = json!(since);
    if next_view {
        // The runner can take it; the set scene's reply says it was set.
        // The deadline is six hours on, as in Prefrontal's samples.
        reply["next_view_supported"] = json!(true);
        reply["next_view_at_ms"] = json!(now + 6 * 3_600_000);
        if scene == Scene::NextViewSet {
            reply["apply_mode"] = json!("next_view");
        }
    }
    reply["model_before"] = json!({"provider": "anthropic", "model": "claude-opus-5-5"});
    reply["model_after"] = reply["model_before"].clone();
    reply["tools_added"] = json!(["hire"]);
    reply["tools_removed"] = json!(["hire_legacy"]);
    reply["tool_modules"] = json!({"hire": "prefrontal", "hire_legacy": "prefrontal"});
    reply["tools_changed"] = json!([{
        "name": tool,
        "module": "aft",
        "before_schema": {"type": "object", "properties": {"command": {"type": "string"}}},
        "after_schema": {"type": "object", "properties": {
            "command": {"type": "string"}, "timeout_ms": {"type": "integer"}
        }},
    }]);
    reply["system_text"] = json!([
        {"change": "changed", "module": "alfonso-say", "diff": PERSONA},
        {"change": "changed", "module": "magic-context", "diff": MEMORY},
    ]);
    let pending = wire::pending(json!({ "result": reply }).to_string().as_bytes())
        .expect("the scene's reply reads");
    let shown = rules::shown(&pending, &s.data.module_names, &s.data.model_names);
    let Some(Dialog::PlanChange(opened)) = &mut *s.windows.scene_mut().dialog else {
        return;
    };
    let opened: &mut Opened = opened;
    opened.rows = Rows::new(&shown);
    opened.read = Read::Shown {
        pending: Box::new(pending),
        shown,
    };
    if scene == Scene::Applied {
        opened.apply = Apply::Queued { after_turn: false };
        if let Some(plan) = s
            .model
            .agents
            .iter_mut()
            .find(|a| a.id == id)
            .and_then(|a| a.plan.as_mut())
        {
            plan.applies = Some(Applies::NextRun);
        }
    }
}
