//! The title bar's Updates entry and Settings' Updates page while updates
//! are looked for again, which happens on a timer and with every change to
//! what is installed.

use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
use alfonso_core::panes::settings::updates::{Section, Updates};
use alfonso_core::wire::projects::update_check;
use serde_json::json;

use super::{Still, nothing_moved, scene, settle};
use crate::source::catalog_reads::{read_switch_again, stand_in_offers, stand_in_switch};
use crate::state::App;

/// The offer the scene "settings-updates-catalog" lists, as the read numbered
/// `read` gave it.
fn offers(read: u64) -> Projection {
    let reply = json!({"result": {
        "packages": [{
            "kind": "persona", "name": "@cortexkit/persona-cto", "version": "1.0.0",
            "pinned": true, "selected": true, "here": "active",
            "publisher": {"scope": "@cortexkit"},
            "used_by": {"agents": [], "projects": []},
            "update": {"version": "1.0.1"},
        }],
        "updates": {"checked_at_ms": 1, "complete": true},
    }});
    Projection::from_read(
        update_check::installed_reply(reply.to_string().as_bytes()).unwrap(),
        DiscoveryStamp {
            generation: 1,
            target: "local:1".into(),
            accepted_read: read,
        },
        Freshness::Current,
    )
}

fn facts(s: &mut App) -> &mut Updates {
    &mut s
        .data
        .updates
        .as_mut()
        .expect("the page has a source")
        .facts
}

#[test]
fn a_check_for_updates_leaves_the_entry_and_the_page_standing() {
    let mut faults = Vec::new();
    for name in [
        "settings-updates-ready",
        "settings-updates-restart",
        "settings-updates-catalog",
        "settings-updates-catalog-incomplete",
        "settings-updates-current",
        "settings-updates-mixed",
        "settings-updates-skipped",
        "settings-updates-unavailable",
    ] {
        let mut rt = scene(name);
        let known = facts(&mut rt.state).clone();
        let mut still = Still::at_rest(&mut rt, name);
        assert!(
            still.shows("This computer") || still.shows("Skipped"),
            "{name} lists nothing that a check could move"
        );
        type Check = fn(&mut Updates);
        let checks: [(&str, Check); 3] = [
            ("the check runs", |facts| {
                facts.computer.take(Section::Checking);
                facts.catalog.take(Section::Checking);
            }),
            ("the check failed", |facts| {
                facts.computer.take(Section::Unavailable);
                facts.catalog.take(Section::Unavailable);
            }),
            ("the watch opens again", |facts| {
                facts.computer.take(Section::Checking);
                facts.catalog.take(Section::Unavailable);
            }),
        ];
        for (step, check) in checks {
            still.through(&mut rt, step, &[], |rt| {
                rt.update(|s, _| check(facts(s)));
                rt.frame(0.);
            });
        }
        still.through(&mut rt, "the same answer", &[], |rt| {
            rt.update(|s, _| {
                facts(s).computer.take(known.computer);
                facts(s).catalog.take(known.catalog);
            });
            rt.frame(0.);
        });
        faults.extend(still.found());
    }
    nothing_moved(faults);
}

/// The review buttons of a live page act only on an offer that is current,
/// and the switch over them only on a value read over the link that is up.
/// While either is read again there is none, and both look as they did.
#[test]
fn offers_and_the_switch_read_again_stay_as_they_were() {
    let mut rt = scene("settings-updates-catalog");
    let switch = || serde_json::from_value(json!({"on": false, "log_position": 0})).ok();
    rt.update(|s, _| {
        s.data.updates.as_mut().unwrap().record = None;
        stand_in_offers(s, |held| *held = Some(offers(1)));
        stand_in_switch(s, switch());
    });
    settle(&mut rt, 4);
    let mut still = Still::at_rest(&mut rt, "Updates with offers");
    assert!(still.shows("CTO persona"));
    assert!(!still.shows("Unavailable"));
    type Step = Box<dyn FnOnce(&mut App)>;
    let steps: [(&str, Step); 6] = [
        (
            "a notice",
            Box::new(|s| stand_in_offers(s, |held| held.as_mut().unwrap().invalidate())),
        ),
        ("the read failed", Box::new(|s| read_switch_again(s, false))),
        (
            "the link is new",
            Box::new(|s| {
                read_switch_again(s, true);
                stand_in_offers(s, |held| *held = None);
            }),
        ),
        (
            "the same offers",
            Box::new(|s| stand_in_offers(s, |held| *held = Some(offers(2)))),
        ),
        (
            "the same switch",
            Box::new(move |s| stand_in_switch(s, switch())),
        ),
        (
            "the same again",
            Box::new(|s| stand_in_offers(s, |held| *held = Some(offers(3)))),
        ),
    ];
    for (step, run) in steps {
        still.through(&mut rt, step, &[], |rt| {
            rt.update(|s, _| run(s));
            rt.frame(0.);
        });
    }
    still.nothing_moved();
}
