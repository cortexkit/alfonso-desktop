//! The same fleet with and without a reported failure on Stella's last turn.

use alfonso_core::appearance::Theme;
use serde_json::{Value, json};

use crate::{Scene, shown::ShownBy, state::App};

pub(crate) const FONSO: &str = "Stella";
pub(crate) const NARROW_NAME: &str = "StellaCarson";
const FAILED: &str =
    include_str!("../fixtures/fleet-status-v1-0.1.1/response.last-turn-failed.json");
const RECOVERED: &str =
    include_str!("../fixtures/fleet-status-v1-0.1.1/response.last-turn-recovered.json");

/// Keep the same chat and activity in the comparisons: only the failure
/// member of its fleet row differs.
pub(crate) fn report(s: &mut App, agent: &str, failed_at: Option<i64>) {
    let response: Value = serde_json::from_str(if failed_at.is_some() {
        FAILED
    } else {
        RECOVERED
    })
    .expect("the fleet capture reads");
    let mut row = response["agents"][0].clone();
    row["agentId"] = json!(agent);
    row["activity"] = json!("idle");
    if let Some(at) = failed_at {
        row["last_turn_failed"]["at_ms"] = json!(at);
    }
    let row = serde_json::from_value(row).expect("the fleet row reads");
    ShownBy::apply_key(&mut s.data.residences, agent, |fleet| {
        if fleet.rows.get(agent) == Some(&row) {
            return false;
        }
        fleet.rows.insert(agent.to_owned(), row);
        true
    });
}

#[derive(Clone, Copy)]
enum Place {
    Rail,
    Collapsed,
    Fleet,
    NarrowFleet,
}

fn show(s: &mut App, place: Place, failed: bool, theme: Theme) {
    setup(s, !matches!(place, Place::Collapsed), failed);
    s.pick_theme(theme);
    if matches!(place, Place::NarrowFleet) {
        name_for_narrow_card(s);
    }
    if matches!(place, Place::Fleet | Place::NarrowFleet) {
        s.show_view_keyed("Fleet");
    }
}

pub(crate) fn name_for_narrow_card(s: &mut App) {
    if let Some(agent) = s.model.agents.iter_mut().find(|agent| agent.id == FONSO) {
        agent.name = NARROW_NAME.into();
    }
}

pub(crate) fn setup(s: &mut App, open: bool, failed: bool) {
    let at = s.model.now - 5 * 60 * 60 * 1000;
    s.model
        .agents
        .retain(|agent| ["Clio", "Abel", FONSO].contains(&agent.id.as_str()));
    for agent in &mut s.model.agents {
        if agent.id == FONSO {
            agent.since = at;
        }
        if agent.id == "Abel" {
            agent.name = "AbelOfTheNorthObservatoryWithAnUnbrokenName".into();
            agent.project = "ObservatoryProjectWithAnUnbrokenTitle".into();
        }
    }
    *s.windows.scene_mut().rail_open = open;
    report(s, FONSO, failed.then_some(at));
}

macro_rules! scene {
    ($name:literal, $place:ident, $failed:literal, $theme:ident) => {
        (concat!("stopped-error-", $name), |s| {
            show(s, Place::$place, $failed, Theme::$theme)
        })
    };
}

pub(crate) const SCENES: &[Scene] = &[
    scene!("rail-light-before", Rail, false, Light),
    scene!("rail-light-after", Rail, true, Light),
    scene!("rail-warm-before", Rail, false, Warm),
    scene!("rail-warm-after", Rail, true, Warm),
    scene!("collapsed-light-before", Collapsed, false, Light),
    scene!("collapsed-light-after", Collapsed, true, Light),
    scene!("collapsed-warm-before", Collapsed, false, Warm),
    scene!("collapsed-warm-after", Collapsed, true, Warm),
    scene!("fleet-light-before", Fleet, false, Light),
    scene!("fleet-light-after", Fleet, true, Light),
    scene!("fleet-warm-before", Fleet, false, Warm),
    scene!("fleet-warm-after", Fleet, true, Warm),
    scene!("narrow-fleet-light-before", NarrowFleet, false, Light),
    scene!("narrow-fleet-light-after", NarrowFleet, true, Light),
    scene!("narrow-fleet-warm-before", NarrowFleet, false, Warm),
    scene!("narrow-fleet-warm-after", NarrowFleet, true, Warm),
];
