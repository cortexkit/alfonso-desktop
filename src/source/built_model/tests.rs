use alfonso_core::wire::Link;
use serde_json::json;

use super::*;

const NOW: i64 = 1_760_000_000_000;

fn data() -> Data {
    let mut data = Data::new(Link::Connecting);
    for agent in ["planner", "scout"] {
        let row = json!({
            "agentId": agent, "activity": "busy",
            "residence": {"harness": "broca", "session": format!("ses_{agent}"), "state": "active"},
        });
        data.residences
            .rows
            .insert(agent.into(), serde_json::from_value(row).unwrap());
    }
    data
}

fn step(number: u64, agent: &str) -> alfonso_core::wire::steps::Event {
    let reply = json!({"through": format!("c{number}"), "rows": [{
        "cursor": format!("c{number}"), "harness": "broca", "source": "runner",
        "step_ref": format!("attempt-{number}"), "session": format!("ses_{agent}"),
        "occurred_at_ms": NOW as u64 + number, "prompt": 100, "cache_read": 90,
        "verdict": "stable", "prompt_dropped": false
    }]});
    alfonso_core::wire::steps::Event::Reply(serde_json::from_value(reply).unwrap())
}

/// A reply being written is no part of the model: its words build
/// nothing, whichever chat they are in.
#[test]
fn words_of_a_reply_build_no_model() {
    let mut data = data();
    let mut built = Built::default();
    let held = built.again(&data, NOW, &Model::sample(NOW)).unwrap();
    assert!(built.again(&data, NOW, &held).is_none(), "nothing changed");
    let key = ("broca".to_owned(), "ses_planner".to_owned());
    let before = crate::shown::write_stamp();
    data.hold_chat_page(&key, &json!({"messages": []}));
    data.chat_writes(
        &key,
        &json!({"messageId": "m1", "role": "assistant", "parts": [{"type": "text", "text": "Yes"}]}),
    );
    assert_ne!(crate::shown::write_stamp(), before, "the chat changed");
    assert!(built.again(&data, NOW, &held).is_none());
    assert!(
        built.again(&data, NOW + 60_000, &held).is_some(),
        "the minute moves the ages"
    );
}

/// An archived Fonso's computer is named by the model, so a rename there
/// makes the model again, with nothing else read. A read of the list that
/// changes no name doesn't.
#[test]
fn a_rename_names_an_archived_fonsos_computer_anew() {
    use alfonso_core::model::Place;
    use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};

    const STUDIO: &str = "9f72ea0cf49536e3c66c787f705186df";
    let mut data = data();
    let planner = serde_json::from_value(json!({
        "agentId": "planner", "displayName": "Planner", "tag": "", "labels": [], "role": "head",
    }))
    .unwrap();
    data.fleet.agents.insert("planner".into(), planner);
    let place = Place {
        agent_id: "planner".into(),
        status: "archived".into(),
        holder_name: None,
        holder_box: None,
        archive_id: Some("file".into()),
        archived_on: Some(STUDIO.into()),
        archived_on_name: Some("The name it had then".into()),
        stale: false,
        moving: None,
    };
    crate::shown::ShownBy::quiet(&mut data.places)
        .by_agent
        .insert("planner".into(), place);
    let list = |data: &mut Data, name: &str, tunnel: &str| {
        data.apply_computer_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
            name: Some("Desk".into()),
            devices: vec![Device {
                fingerprint: STUDIO.into(),
                name: Some(name.into()),
                class: "computer".into(),
                trust: Some("verified".into()),
                tunnel: tunnel.into(),
                ..Device::default()
            }],
            ..Inventory::default()
        }));
        data.follow_computer_names()
    };
    let named = |model: &Model| {
        let place = model.agent("planner").unwrap().place.clone();
        place.unwrap().archived_on_name.unwrap()
    };
    let mut built = Built::default();
    assert!(list(&mut data, "Studio", "dormant"));
    let first = built.again(&data, NOW, &Model::sample(NOW)).unwrap();
    assert_eq!(named(&first), "Studio");
    assert!(!list(&mut data, "Studio", "established"), "no name changed");
    assert!(built.again(&data, NOW, &first).is_none());
    assert!(list(&mut data, "desk", "established"));
    let second = built.again(&data, NOW, &first).unwrap();
    assert_eq!(named(&second), "desk \u{b7} 9f72ea0c");
}

#[test]
fn one_fonsos_step_makes_only_its_own_turns_again() {
    let mut data = data();
    data.receive_step(step(1, "planner"));
    data.receive_step(step(2, "scout"));
    data.publish_steps();
    let mut built = Built::default();
    let first = built.again(&data, NOW, &Model::sample(NOW)).unwrap();
    data.receive_step(step(3, "scout"));
    data.publish_steps();
    let second = built.again(&data, NOW, &first).unwrap();
    assert!(second.cache["planner"].same(&first.cache["planner"]));
    assert_eq!(second.turns("scout").len(), 2);
    let changed = second.changes_from(&first);
    assert_eq!(changed, (["scout".to_owned()].into(), false));
    assert!(model(&data, NOW).same_contents(&second), "as built whole");
}
