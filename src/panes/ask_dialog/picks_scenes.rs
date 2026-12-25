//! Pictures of approval cards with lists to choose from: Browser and
//! Computer Use's card for turning Calendar on, whose Allow names this
//! computer's check; Approvals' pinned Garden Planner card with nothing
//! picked, so Allow is greyed and names the list it waits for; the same
//! with picks made; the same after its lists changed while the person
//! chose; and long words in every label. Each card is a pinned sample:
//! `ability-access-v8/ability-turn-on.json`, as Approvals lists it, and
//! `consent-card-picks-v1.1`. Nothing is sent.

use alfonso_core::wire::consent::{self, Update};
use serde_json::{Value, json};

use super::{Dialog, open};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-picks-ability", |s| show(s, Picture::Ability)),
    ("approval-picks-none", |s| show(s, Picture::None)),
    ("approval-picks-picked", |s| show(s, Picture::Picked)),
    ("approval-picks-changed", |s| show(s, Picture::Changed)),
    ("approval-picks-long", |s| show(s, Picture::Long)),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Picture {
    Ability,
    None,
    Picked,
    Changed,
    Long,
}

/// Browser and Computer Use's request for turning Calendar on for
/// `agent`, as Approvals lists it: the request's members in the record's
/// camel case, pending since `now`.
pub(crate) fn ability_record(agent: &str, label: &str, now: i64) -> Value {
    let request: Value = serde_json::from_str(include_str!(
        "../../../fixtures/ability-access-v8/ability-turn-on.json"
    ))
    .expect("the pinned card request");
    let params = &request["params"];
    json!({
        "elicitationId": "el_ability_calendar",
        "kind": params["kind"],
        "title": params["title"],
        "prompt": params["prompt"],
        "options": params["options"],
        "default": params["default"],
        "cardPicks": params["card_picks"],
        "picksDigest": params["picks_digest"],
        "requirePresence": params["require_presence"],
        "target": params["target"],
        "scope": params["scope"],
        "urgency": params["urgency"],
        "state": "pending",
        "createdAtMs": now,
        "expiresAtMs": now + params["expires_in_ms"].as_i64().unwrap_or_default(),
        "subject": {"agentId": agent, "headAgentId": agent, "label": label},
    })
}

/// Approvals' pinned cases for Garden Planner's picks.
pub(crate) fn garden_cases() -> Value {
    serde_json::from_str(include_str!(
        "../../../fixtures/consent-card-picks-v1.1/cases.json"
    ))
    .expect("the pinned picks cases")
}

/// Garden Planner's card as the desktop first reads it (version 1 of its
/// lists), for `agent`, pending since `now`.
pub(crate) fn garden_record(agent: &str, label: &str, now: i64) -> Value {
    let mut record = garden_cases()["desktop_pending"]["reply"]["body"]["result"].clone();
    record["createdAtMs"] = json!(now);
    record["expiresAtMs"] = json!(now + 1_560_000);
    record["subject"] = json!({"agentId": agent, "headAgentId": agent, "label": label});
    record
}

/// Puts `record` among the cards and opens it.
pub(crate) fn install(s: &mut App, record: &Value) -> String {
    let card = consent::card(record).expect("a card with picks");
    let id = card.id.clone();
    s.data.approvals.apply(Update::All(vec![card]));
    s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    assert!(open(
        s,
        crate::dialog::one_holder::By::Itself(s.windows.first_id()),
        &id
    ));
    id
}

fn pick(s: &mut App, key: &str, id: &str) {
    if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
        opened.card_picks.toggle(key, id);
    }
}

fn show(s: &mut App, picture: Picture) {
    if !s.sample() {
        return;
    }
    s.windows.scene_mut().gate.look_only();
    let agent = s
        .model
        .agents
        .first()
        .map(|agent| (agent.id.clone(), agent.name.clone()));
    let (agent, label) = agent.unwrap_or_else(|| ("agent-alf".into(), "Alma".into()));
    let now = s.model.now;
    if picture == Picture::Ability {
        install(s, &ability_record(&agent, &label, now));
        pick(s, "calendar", "s898b9c42b6ecab7008ef9553");
        return;
    }
    let mut record = garden_record(&agent, &label, now);
    if picture == Picture::Long {
        let unbroken = |word: &str| word.repeat(3);
        let sections = &mut record["cardPicks"]["sections"];
        sections[0]["label"] = json!(unbroken("CalendarsForTheWholeGardenTeam"));
        sections[0]["options"][0]["label"] = json!(unbroken("OrchardShiftsAndHarvestDays"));
        sections[1]["options"][0]["label"] = json!(unbroken("GardenClubNeighbours"));
        record["title"] = json!(unbroken("InstallGardenPlannerEverywhere"));
    }
    install(s, &record);
    if matches!(picture, Picture::Picked | Picture::Changed | Picture::Long) {
        pick(s, "calendars", "orchard");
        pick(s, "chats", "garden-club");
    }
    if picture == Picture::Changed {
        // Approvals changed the lists while the person chose: version 2,
        // which no longer offers the orchard's calendar.
        let mut newer = garden_cases()["answer_refusals"]["stale-digest"]["reply"]["body"]
            ["result"]["elicitation"]
            .clone();
        newer["createdAtMs"] = record["createdAtMs"].clone();
        newer["expiresAtMs"] = record["expiresAtMs"].clone();
        newer["subject"] = record["subject"].clone();
        let card = consent::card(&newer).expect("the changed card");
        let picks = card.picks.clone().and_then(Result::ok);
        s.data.approvals.apply(Update::Changed(Box::new(card)));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.scene_mut().dialog {
            opened.card_picks.take(picks.as_ref());
        }
    }
}
