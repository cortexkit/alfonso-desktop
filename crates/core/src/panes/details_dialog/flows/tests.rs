use serde_json::{Value, json};

use super::*;
use crate::wire::flows::{self, Flows, GroupKey, StateFilter, Tab};

#[test]
fn a_switch_and_a_missing_persona_list_are_said_in_plain_words() {
    assert_eq!(
        switch_label(TURN_OFF, "Tidy this Fonso’s board"),
        "Turn off Tidy this Fonso’s board"
    );
    assert_eq!(
        switch_label(TURN_ON, "Clean up old notes"),
        "Turn on Clean up old notes"
    );
    assert_eq!(
        persona_failure("Owner"),
        "Agent Coordination couldn’t list the automations Owner’s persona gives it."
    );
}

/// The Flows place's helper that the Flows tab's Open in Flows link calls:
/// whatever the place last showed, the flow opens picked, with its group
/// open and nothing filtering it out of sight.
#[test]
fn a_flow_shown_in_the_flows_place_is_picked_and_in_sight() {
    let sample: Value =
        serde_json::from_str(fixture!("flows-phone-v1/overview-managed-by-persona.json"))
            .expect("pinned overview");
    let (overview, unreadable) = flows::overview(
        &json!({"as_of_ms": 1_777_593_600_000_i64, "flows": sample["flows"], "removed_count": 0}),
    )
    .unwrap();
    assert!(unreadable.is_empty(), "{unreadable:?}");
    let tidy = overview
        .flows
        .iter()
        .find(|flow| flow.id == "board-tidy_07c544b3a1b95f5e")
        .expect("the pinned board tidy");
    let mut held = Flows::default();
    held.scope = Some("agent_phone_owner".into());
    held.tab = Tab::Templates;
    held.filter = StateFilter::Failed;
    place::show_flow(&mut held, tidy);
    assert_eq!(held.scope, None);
    assert_eq!(held.tab, Tab::Flows);
    assert_eq!(held.filter, StateFilter::All);
    assert_eq!(held.picked.as_deref(), Some("board-tidy_07c544b3a1b95f5e"));
    assert!(held.opened.contains(&GroupKey("board-tidy".into())));
}
