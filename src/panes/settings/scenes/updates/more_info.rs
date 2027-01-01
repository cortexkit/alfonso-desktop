//! Pictures of the automatic package updates card, with no live source.

use super::{Computer, Finish, Section, Updates, current, light_report, pending};
use crate::state::App;
use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
use alfonso_core::wire::projects::{automatic::Answer, update_check};
use serde_json::json;

fn show(s: &mut App, facts: fn(Option<i64>) -> Updates, message: bool) {
    light_report(s, facts);
    s.pick_accent(alfonso_core::appearance::Accent::Ink);
    let setting = json!({
        "on": true, "log_position": 1, "changed_at_ms": 1,
        "changed_on": "a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0",
    });
    let reply = json!({"result": {
        "packages": [], "updates": {"checked_at_ms": 1, "complete": true},
        "auto_updates": setting,
    }});
    let snapshot = update_check::installed_reply(reply.to_string().as_bytes()).unwrap();
    let setting = snapshot.automatic.clone().unwrap();
    let offers = Projection::from_read(
        snapshot,
        DiscoveryStamp {
            generation: 1,
            target: "scene".into(),
            accepted_read: 1,
        },
        Freshness::Current,
    );
    crate::source::catalog_reads::stand_in_offers(s, |slot| *slot = Some(offers));
    let answer = message.then(|| Answer::Changed(Some(setting.clone())));
    crate::source::catalog_reads::picture_switch(s, &setting, answer);
}

pub(super) fn closed(s: &mut App) {
    show(s, current, false);
}

pub(super) fn message(s: &mut App) {
    show(s, current, true);
}

pub(super) fn edge(s: &mut App) {
    show(s, edge_facts, false);
}

fn edge_facts(checked: Option<i64>) -> Updates {
    let mut facts = current(checked);
    // Put the Catalog near the bottom under a long list of software updates.
    facts.computer = Section::Known(Computer {
        pending: (1..=16)
            .map(|n| {
                pending(
                    &format!("helper-{n}"),
                    &format!("Computer Helper for Research, Writing and Reviewing Documents {n}"),
                    "0.1.0",
                    "0.1.1",
                    Finish::ModuleRestarts,
                )
            })
            .collect(),
        ..Computer::default()
    });
    facts
}
