use crate::gate::Operation;
use crate::wire::flows::{Flow, Flows, Toggle};

pub fn toggle_operation(id: &str, action: Toggle) -> Operation {
    Operation {
        kind: action.op().name(),
        target: id.into(),
        choice: match action {
            Toggle::Pause => "pause",
            Toggle::Resume => "resume",
        }
        .into(),
    }
}

pub fn toggle_label(action: Toggle) -> &'static str {
    match action {
        Toggle::Pause => "Pause",
        Toggle::Resume => "Resume",
    }
}

#[derive(Clone, Copy)]
pub struct ToggleControl {
    pub action: Toggle,
    pub label: &'static str,
    pub hint: &'static str,
    pub enabled: bool,
}

pub fn toggle_control(held: &Flows, flow: &Flow) -> Option<ToggleControl> {
    if !flow.stored()
        || flow.first_attempt().is_some()
        || flow.state == "removed"
        || flow.restore.is_some()
    {
        return None;
    }
    let pending = held.toggling(&flow.id);
    let action = pending.or_else(|| allowed_toggle(flow))?;
    let label = match (action, pending.is_some()) {
        (Toggle::Pause, true) => "Pausing…",
        (Toggle::Resume, true) => "Resuming…",
        (_, false) => toggle_label(action),
    };
    Some(ToggleControl {
        action,
        label,
        hint: match action {
            Toggle::Pause => {
                "Pausing also stops a run that’s under way. It stays paused until you resume it, also when a new version comes."
            }
            Toggle::Resume
                if flow.display.when.as_ref().and_then(|when| when.repeats) == Some(true) =>
            {
                "It goes on from its next time. Runs it missed aren’t made up for."
            }
            Toggle::Resume => "Resume this automation.",
        },
        enabled: pending.is_none() && held.uninstalling.as_deref() != Some(&flow.id),
    })
}

fn allowed_toggle(flow: &Flow) -> Option<Toggle> {
    let allowed = flow.allowed_actions?;
    if flow.state == "disabled" {
        allowed.resume.then_some(Toggle::Resume)
    } else {
        allowed.pause.then_some(Toggle::Pause)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::panes::flows::uninstallable;
    use crate::wire::flows::overview;
    use serde_json::{Value, json};

    // These rows supply allowed_actions, which the pinned Basal replies in
    // fixtures/flows-phone-v1 don't include yet.
    fn row(state: &str, projected: bool, member: Option<Value>, owned: bool) -> Flow {
        let mut row = json!({"flow_id": "morning", "title": "Morning", "version": 1,
            "state": state, "projected": projected});
        if let Some(member) = member {
            row["allowed_actions"] = member;
        }
        if owned {
            row["owner"] = json!("alfonso");
        }
        overview(&json!({"flows": [row]}))
            .unwrap()
            .0
            .flows
            .remove(0)
    }

    #[test]
    fn flow_toggle_and_uninstall_take_the_list_as_authority_when_present() {
        let held = Flows::default();
        for (state, member, owned, action, uninstall) in [
            ("enabled", None, true, None, true),
            ("enabled", None, false, None, false),
            ("enabled", Some(json!([])), true, None, false),
            ("enabled", Some(json!(["resume"])), true, None, false),
            ("disabled", Some(json!(["pause"])), true, None, false),
            (
                "enabled",
                Some(json!(["pause", "uninstall"])),
                false,
                Some(Toggle::Pause),
                true,
            ),
            (
                "disabled",
                Some(json!(["resume", "another action"])),
                true,
                Some(Toggle::Resume),
                false,
            ),
            (
                "enabled",
                Some(json!(["pause", "resume"])),
                true,
                Some(Toggle::Pause),
                false,
            ),
            (
                "disabled",
                Some(json!(["pause", "resume"])),
                true,
                Some(Toggle::Resume),
                false,
            ),
            (
                "pending_approval",
                Some(json!(["pause"])),
                true,
                None,
                false,
            ),
            (
                "removed",
                Some(json!(["pause", "resume"])),
                true,
                None,
                false,
            ),
        ] {
            let flow = row(state, false, member, owned);
            assert_eq!(
                toggle_control(&held, &flow).map(|c| c.action),
                action,
                "{state}"
            );
            assert_eq!(uninstallable(&flow), uninstall, "{state}");
        }
        let projected = row("enabled", true, Some(json!(["pause"])), true);
        assert!(toggle_control(&held, &projected).is_none());
    }
}
