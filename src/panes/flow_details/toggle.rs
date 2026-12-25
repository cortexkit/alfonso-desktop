use alfonso_core::{panes::flows::ToggleControl, wire::flows::Toggle};
use rune::text;

use crate::ui::scale::{META, PLAIN_ACTION_LABEL};

use super::{
    App, CONTROL_REGULAR, Component, Controls, El, Flow, InWindow, Painted, RADIUS_CONTROL,
    Reviewed, S4, S12, Tx, col, picked, row, rules,
};

#[derive(PartialEq)]
pub(super) struct ReviewedToggle {
    flow: Reviewed,
    action: Toggle,
}

pub(super) fn draw(
    s: &InWindow,
    pane: u64,
    controls: &mut Controls,
    flow: &Flow,
    control: ToggleControl,
) -> El {
    let p = &s.palette;
    let reviewed = Painted::bind(
        &mut controls.toggle,
        &mut controls.revision,
        ReviewedToggle {
            flow: Reviewed::of(&s.data.flows, &s.model, flow),
            action: control.action,
        },
        control.label,
    );
    let revision = reviewed.revision;
    let button = row()
        .key(format!("flow-{pane}-toggle"))
        .drawn_rect_into(&reviewed.rect)
        .role("button")
        .label(control.label)
        .focusable(false)
        .disabled(!control.enabled)
        .cursor(crate::ui::hand_if(control.enabled))
        .h(CONTROL_REGULAR)
        .px(S12)
        .radius(RADIUS_CONTROL)
        .center_y()
        .border(1., p.ink.alpha(0.25))
        .border_layout()
        .child(text(control.label).font(PLAIN_ACTION_LABEL).color(p.ink))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if reviewed.painted() {
                press(s, pane, &reviewed.action, tx);
            }
        });
    col()
        .gap(S4)
        .child(row().key(format!("toggle-{revision}")).child(button))
        .child(
            text(control.hint)
                .font(META)
                .color(p.ink_3)
                .min_w(0.)
                .wrap(),
        )
}

fn press(s: &mut App, pane: u64, drawn: &ReviewedToggle, tx: &mut Tx) {
    let held = &s.data.flows;
    if tx.key_repeat()
        || !s
            .shown_panes(tx.window_key())
            .contains(&(pane, Component::FlowDetails))
    {
        return;
    }
    let Some(flow) = picked(s, tx.window_key()).filter(|flow| {
        drawn.flow.is(held, &s.model, flow)
            && rules::toggle_control(held, flow)
                .is_some_and(|c| c.enabled && c.action == drawn.action)
    }) else {
        return;
    };
    let (id, scope) = (flow.id.clone(), held.scope.clone());
    let operation = rules::toggle_operation(&id, drawn.action);
    // Both actions share one button, so a double click cannot reverse a
    // change that the overview confirmed between its clicks.
    if s.allows(&format!("flow-toggle-{id}"), &operation, tx) {
        crate::source::place_writes::toggle(s, id, scope, drawn.action);
    }
}

pub(super) fn key(s: &mut App, pane: u64, tx: &mut Tx) -> bool {
    let shown = s
        .windows
        .get(tx.window_key())
        .panes
        .flow_details
        .controls
        .borrow()
        .get(&pane)
        .and_then(|c| c.toggle.upgrade());
    if let Some(shown) = shown.filter(|b| b.painted()) {
        press(s, pane, &shown.action, tx);
        return true;
    }
    false
}
