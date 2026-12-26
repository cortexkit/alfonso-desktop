use alfonso_core::{panes::flows::ToggleControl, wire::flows::Toggle};
use rune::text;

use crate::ui::scale::{META, PLAIN_ACTION_LABEL};

use super::{
    App, CONTROL_REGULAR, Component, Controls, El, InWindow, Painted, RADIUS_CONTROL, Reviewed, S4,
    S12, Tx, col, flows, row, rules, says_replaced, says_unreached,
};

#[derive(PartialEq)]
pub(super) struct ReviewedToggle {
    flow: Reviewed,
    action: Toggle,
}

impl ReviewedToggle {
    pub(super) fn reviewed(&self) -> &Reviewed {
        &self.flow
    }
}

pub(super) fn draw(
    s: &InWindow,
    pane: u64,
    controls: &mut Controls,
    flow: Reviewed,
    control: ToggleControl,
) -> El {
    let p = &s.palette;
    let reviewed = Painted::bind(
        &mut controls.toggle,
        &mut controls.revision,
        ReviewedToggle {
            flow,
            action: control.action,
        },
        control.label,
    );
    let revision = reviewed.revision;
    let ink = reviewed.action.flow.label_ink(control.enabled, p);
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
        .child(text(control.label).font(PLAIN_ACTION_LABEL).color(ink))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            if reviewed.painted() {
                press(s, pane, &reviewed.action, tx);
            } else {
                says_replaced(s, pane, tx);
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
    if tx.key_repeat()
        || !s
            .shown_panes(tx.window_key())
            .contains(&(pane, Component::FlowDetails))
    {
        return;
    }
    let shown = flows::picked(s, tx.window_key()).filter(|(source, flow)| {
        drawn.flow.is(s, source, flow)
            && rules::toggle_control(source.held, flow)
                .is_some_and(|c| c.enabled && c.action == drawn.action)
    });
    let Some((_, flow)) = shown else {
        says_unreached(s, &drawn.flow, tx.window_key());
        return;
    };
    let (id, scope) = (flow.id.clone(), s.data.flows.scope.clone());
    let operation = rules::toggle_operation(&id, drawn.action);
    let operation = drawn.flow.place.operation(None, operation);
    // Both actions share one button, so a double click cannot reverse a
    // change that the overview confirmed between its clicks.
    if !s.allows(&drawn.flow.control("flow-toggle"), &operation, tx) {
        return;
    }
    match drawn.flow.pressed() {
        None => crate::source::place_writes::toggle(s, id, scope, drawn.action),
        Some(at) => {
            crate::source::place_writes::toggle_there(s, &at, id, scope, drawn.action);
        }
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
    says_replaced(s, pane, tx)
}
