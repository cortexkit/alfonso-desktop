//! Pictures of the flows of a paired computer beside this one's. The replies
//! are synthetic and go through the live decoders; nothing is connected.

use alfonso_core::wire::SnapshotEvent;
use alfonso_core::wire::flows::{self, GroupKey, Scope, There, Trouble};
use serde_json::{Value, json};

use super::App;
use super::scenes::story;
use crate::source::flow_reads::{Homes, scene_there};

/// The pairing that [`crate::source::Data::scene_away`] puts a Fonso on.
const REEF: &str = "scene-computer";
/// When Reef last answered, in the pictures where it no longer does.
const EARLIER: i64 = 55 * 60_000;
/// The flows these pictures keep of this computer's sample list.
const OWN: [&str; 4] = [
    "t1",
    "docs-0",
    "remind-at_0a1b2c3d4e5f6071",
    "word-checks-watch",
];
const WATCH: &str = "disk-space-watch";
/// The Fonso who lives on Reef in the picture that picks one.
const THERE: &str = "Clio";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("flows-there", |s| list(s, Reef::Answers)),
    ("flows-there-warm", |s| warm(s, |s| list(s, Reef::Answers))),
    ("flows-there-picked", picked),
    ("flows-there-picked-warm", |s| warm(s, picked)),
    ("flows-there-away", |s| {
        list(s, Reef::Away);
        pick(s, WATCH);
    }),
    ("flows-there-never", |s| list(s, Reef::Never)),
    ("flows-there-old", |s| {
        list(s, Reef::Refuses(Trouble::TooOld))
    }),
    ("flows-there-not-shared", |s| {
        list(s, Reef::Refuses(Trouble::NotShared));
    }),
    ("flows-there-fonso", fonso),
    ("flows-there-armed", |s| {
        picked(s);
        s.data.change_flows(Some(REEF), |held| {
            held.armed = Some((WATCH.into(), std::time::Instant::now()));
        });
    }),
    ("flows-there-key", needs_key),
    ("flows-there-long", long),
];

/// How Reef answers in a picture.
#[derive(Clone, Copy)]
enum Reef {
    Answers,
    /// It answered before, and doesn't now.
    Away,
    Never,
    Refuses(Trouble),
}

fn warm(s: &mut App, scene: impl FnOnce(&mut App)) {
    s.pick_theme(alfonso_core::appearance::Theme::Warm);
    scene(s);
}

/// Three flows of Reef: one more reminder, one more watch of a package this
/// computer has, too, and one made by a Fonso there.
fn rows(now: i64) -> Vec<Value> {
    let ran = |ago: i64| json!({"outcome": "succeeded", "at_ms": now - ago});
    vec![
        json!({
            "flow_id": "remind-at_77c1", "title": "Remind Clio at 20:00", "state": "enabled",
            "purpose": "“Water the plants by the window.”", "version": 1, "owner": THERE,
            "template": "remind-at", "expires_at_ms": now + 3_600_000, "name": {
                "text": "Remind Clio at 20:00", "parts": [{"text": "Remind Clio at 20:00"}],
            },
            "allowed_actions": ["pause", "uninstall"],
        }),
        json!({
            "flow_id": "watch-file_90", "title": "Menu of the week", "state": "enabled",
            "purpose": "Wakes Clio when the menu’s file changes.", "version": 1, "owner": THERE,
            "template": "watch-file", "last_run": ran(12 * 60_000), "name": {
                "text": "Menu of the week", "parts": [{"text": "Menu of the week"}],
            },
            "allowed_actions": ["pause", "uninstall"],
        }),
        json!({
            "flow_id": WATCH, "title": "Disk space", "state": "enabled", "version": 1,
            "purpose": "Every morning, looks whether the disk is nearly full.",
            "owner": THERE, "made_by": {"kind": "agent", "agent_id": THERE},
            "trigger": "cron 0 7 * * *, UTC", "last_run": ran(8 * 3_600_000),
            "allowed_actions": ["pause", "uninstall"],
        }),
    ]
}

fn details(now: i64) -> Value {
    let mut full = rows(now).remove(2);
    let run = |id: &str, hours: i64| {
        json!({
            "run_id": id, "outcome": "succeeded", "trigger": "schedule",
            "admitted_at_ms": now - hours * 3_600_000,
        })
    };
    full["manifest"] = json!({
        "explanation": "Reads how much room is left on the disk once a day. It wakes Clio when \
                        less than a tenth is free, and does nothing else.",
        "ops": [{"module": "cerebellum", "op": "disk.read"}],
        "sinks": [{"agent": THERE}],
    });
    full["runs"] = json!([run("r1", 8), run("r2", 32), run("r3", 56)]);
    full
}

/// What Reef gave of its flows for `scope`, in a store over the link numbered
/// `link`.
fn reef(link: u64, scope: &Scope, rows: &[Value], how: Reef, now: i64) -> There {
    let mut there = There::new(1);
    there.over_link(Some(link), now);
    let read = || {
        let list = flows::overview(&json!({"as_of_ms": now, "flows": rows})).expect("Reef’s list");
        assert!(list.1.is_empty(), "{:?}", list.1);
        SnapshotEvent::Read(Ok(list))
    };
    match how {
        Reef::Answers => {
            there.take(scope, read(), None, now);
        }
        Reef::Away => {
            there.take(scope, read(), None, now - EARLIER);
            there.over_link(None, now);
        }
        Reef::Never => {
            there.unreached(scope);
        }
        Reef::Refuses(trouble) => {
            let refused = SnapshotEvent::Read(Err("refused".into()));
            there.take(scope, refused, Some(trouble), now);
        }
    }
    let full = flows::details(&details(now)).expect("the flow in full");
    there.flows.details.insert(WATCH.into(), Ok(full.0));
    there
}

/// The sample list of this computer, called Mini, with Reef's flows.
fn list(s: &mut App, how: Reef) {
    story(s, "rest");
    let held = &mut s.data.flows;
    held.picked = None;
    // Shorter than the sample list, so that its end is in the picture.
    if let Some(Ok(own)) = held.lists.get_mut(&None) {
        own.flows.retain(|flow| OWN.contains(&flow.id.as_str()));
        own.removed_count = None;
        // As the module lists them.
        own.flows.sort_by(|a, b| a.id.cmp(&b.id));
    }
    if matches!(how, Reef::Answers) {
        held.opened.insert(GroupKey("remind-at".into()));
    }
    let now = s.model.now;
    let answers = matches!(how, Reef::Answers | Reef::Refuses(_));
    let named = s.data.flows.templates.clone();
    scene_there(&mut s.data, "Mini", (REEF, "Reef"), answers, |link| {
        let mut there = reef(link, &None, &rows(now), how, now);
        there.flows.templates = named;
        there
    });
}

fn pick(s: &mut App, id: &str) {
    super::pick(s, Some(REEF), id.into());
}

pub(super) fn restore_sample(s: &mut App) -> &'static str {
    list(s, Reef::Answers);
    REEF
}

fn picked(s: &mut App) {
    list(s, Reef::Answers);
    pick(s, WATCH);
}

/// A Fonso of Reef picked in the page's picker: that computer's flows alone.
fn fonso(s: &mut App) {
    list(s, Reef::Answers);
    let home = ("broca".to_owned(), "scene-home".to_owned());
    s.data.scene_away(THERE, "Reef", true, &home);
    super::rules::change_scope(&mut s.data.flows, Some(THERE.into()));
    let now = s.model.now;
    let scope = Some(THERE.to_owned());
    let named = s.data.flows.templates.clone();
    scene_there(&mut s.data, "Mini", (REEF, "Reef"), true, |link| {
        let mut there = reef(link, &scope, &rows(now), Reef::Answers, now);
        there.flows.templates = named;
        there
    });
    pick(s, WATCH);
}

/// The flows of `agent`, a Fonso that lives on a paired computer, for the
/// Automations page of its details.
pub(crate) fn of_fonso(s: &mut App, agent: &str) {
    let scope = Some(agent.to_owned());
    let Homes::There(computer) = s.data.flow_homes(&scope) else {
        return;
    };
    let now = s.model.now;
    let mut all = rows(now);
    for row in &mut all {
        row["owner"] = agent.into();
    }
    scene_there(&mut s.data, "Mini", (&computer, "Studio"), true, |link| {
        reef(link, &scope, &all, Reef::Answers, now)
    });
}

/// A flow of Reef whose first install waits for a key: it is added there.
fn needs_key(s: &mut App) {
    list(s, Reef::Answers);
    let recorded: Value = serde_json::from_str(include_str!(
        "../../../fixtures/flows-phone-v1-connect-needed/overview-first-waiting.json"
    ))
    .expect("a recorded reply");
    let mut waits = recorded["response"]["result"]["flows"][0].clone();
    waits["owner"] = THERE.into();
    waits["audience"] = Value::Null;
    let id = waits["flow_id"].as_str().expect("its id").to_owned();
    let now = s.model.now;
    s.clock.pin_sample_at(115_000);
    let mut all = rows(now);
    all.push(waits);
    scene_there(&mut s.data, "Mini", (REEF, "Reef"), true, |link| {
        reef(link, &None, &all, Reef::Answers, now)
    });
    pick(s, &id);
}

/// Long words in every place a name or a title goes.
fn long(s: &mut App) {
    list(s, Reef::Answers);
    let word = "AVeryLongNameWithoutABreak";
    let now = s.model.now;
    let mut all = rows(now);
    for row in &mut all {
        row["title"] = format!("Title{}", word.repeat(3)).into();
        row["purpose"] = format!("Purpose {word} {word} and what it does").into();
        row["name"] = Value::Null;
    }
    let name = format!("The old laptop in the kitchen {}", word.repeat(3));
    scene_there(&mut s.data, "Mini", (REEF, &name), true, |link| {
        reef(link, &None, &all, Reef::Answers, now)
    });
    pick(s, WATCH);
    let refused = format!("{name} refused to pause the automation.");
    s.data.change_flows(Some(REEF), |held| {
        held.failed = Some((WATCH.into(), refused))
    });
}
