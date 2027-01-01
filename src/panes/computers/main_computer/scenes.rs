//! Pictures of settling the main computer, state by state, with no input and
//! no program: laptop, paired with server, each its own main computer, and
//! the lines `ck` would say with everyday names. Registered in
//! `scene_table.rs`.

use alfonso_core::panes::computers::main_computer::{Action, Facts, Held};
use alfonso_core::setup::join::decode_line;
use alfonso_core::wire::computers::{Candidate, DeviceEvent, HubConflict};
use alfonso_core::wire::pairing::Step as PairingStep;
use serde_json::{Value, json};

use super::super::desktop::scenes::{self as account, Step as Account};
use super::super::{Storyboard, storyboard};
use crate::{state::App, views::Component};

/// server's pairing id: the paired computer of the Computers sample scenes.
const SERVER: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
/// studio, a main computer that laptop isn't paired with.
const STUDIO: &str = "4113d54b0b611294b7f595b691c9db54";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Finding,
    Joining,
    BeingJoined,
    /// The step in the row is through.
    Done,
    /// Both have something, in the row of the computer just paired.
    ChoiceInRow,
    Choice,
    /// The numbers aren't there yet.
    Reading,
    /// server uses studio, which laptop isn't paired with.
    PairFirst,
    Steps,
    Asks,
    Waits,
    Failed,
    /// It failed after the other computer was chosen.
    FailedLater,
    Settled,
    Long,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-main-finding", |s| show(s, Scene::Finding, false)),
    ("computers-main-joining", |s| show(s, Scene::Joining, false)),
    ("computers-main-being-joined", |s| {
        show(s, Scene::BeingJoined, false)
    }),
    ("computers-main-done", |s| show(s, Scene::Done, false)),
    ("computers-main-choice-row", |s| {
        show(s, Scene::ChoiceInRow, false)
    }),
    ("computers-main-choice", |s| show(s, Scene::Choice, false)),
    ("computers-main-choice-narrow", |s| {
        show(s, Scene::Choice, true)
    }),
    ("computers-main-reading", |s| show(s, Scene::Reading, false)),
    ("computers-main-pair-first", |s| {
        show(s, Scene::PairFirst, false)
    }),
    ("computers-main-steps", |s| show(s, Scene::Steps, false)),
    ("computers-main-asks", |s| show(s, Scene::Asks, false)),
    ("computers-main-waits", |s| show(s, Scene::Waits, false)),
    ("computers-main-failed", |s| show(s, Scene::Failed, false)),
    ("computers-main-failed-later", |s| {
        show(s, Scene::FailedLater, false)
    }),
    ("computers-main-settled", |s| show(s, Scene::Settled, false)),
    ("computers-main-long", |s| show(s, Scene::Long, true)),
];

/// The program as a scene plays it: core's rules with lines handed to them.
struct Play<'a> {
    s: &'a mut App,
    held: Held,
    seq: u64,
    now: f64,
    ways: Vec<String>,
    name: &'static str,
}

impl Play<'_> {
    fn follow(&mut self, seconds: f64) {
        self.now += seconds;
        self.held.follow(&Facts {
            now: self.now,
            computers: &self.s.data.computers,
            commands: Some(true),
            ways: &self.ways,
            arriving: &[],
            in_sight: true,
        });
    }

    fn say(&mut self, mut line: Value) {
        self.seq += 1;
        line["schema"] = json!("ck.hub.join.event/v1");
        line["seq"] = json!(self.seq);
        self.held.heard(1, decode_line(line.to_string().as_bytes()));
        self.follow(0.);
    }

    fn end(&mut self, exit_code: i32) {
        self.say(json!({"type": "end", "exit_code": exit_code}));
    }

    fn before(&mut self, empty: bool) {
        let items = if empty {
            json!([
                {"kind": "fonsos", "count": 0, "names": []},
                {"kind": "projects", "count": 0, "names": []},
                {"kind": "workspaces", "count": 0, "names": []},
            ])
        } else {
            json!([
                {"kind": "fonsos", "count": 4, "names": ["Cedar", "Robin", "Wren", "Juniper"]},
                {"kind": "projects", "count": 3, "names": ["Website", "Recipes", "Taxes"]},
                {"kind": "workspace_memories", "count": 18, "names": ["Home"]},
                {"kind": "permissions", "count": 12},
            ])
        };
        self.say(json!({"type": "before", "empty": empty, "items": items}));
    }

    fn phase(&mut self, phase: &str, text: String) {
        self.say(json!({"type": "phase", "phase": phase, "text": text}));
    }

    fn question(&mut self, id: u64, kind: &str, body: Value) {
        self.say(json!({
            "type": "question", "id": id, "kind": kind, "title": "Join server?", "body": body,
            "choices": [
                {"label": "Join", "detail": [], "tone": null},
                {"label": "Not now", "detail": [], "tone": null},
            ],
            "selected": 0, "leave": "Not now",
        }));
    }

    fn press(&mut self, action: Action) {
        self.held.press(SERVER, action, Some(self.name), self.now);
    }

    /// Join is pressed, and server is chosen.
    fn choose(&mut self) {
        self.before(false);
        self.question(1, "confirm_join", json!([]));
        self.press(Action::Join);
        self.phase(
            "choosing_hub",
            "Choosing server as the main computer. Connected Devices asks on this computer: \
             \"Verify it’s you\"."
                .into(),
        );
    }

    fn report(&mut self) {
        self.phase("connecting", "Connecting to server.".into());
        self.phase("reading_report", "Finding out what comes along.".into());
        self.say(json!({
            "type": "report", "main_computer": "server", "empty": false,
            "fonsos": [{"name": "Cedar", "renamed_to": null, "merged": false, "returning": false}],
            "staying": [{"name": "Wren", "runs_on": null}],
            "projects": {"count": 3, "changing_place": []},
            "report": {"report_digest": "00"},
        }));
        let body = json!(["Wren stays behind, because server has a Fonso with the same name."]);
        self.question(2, "confirm_report", body);
    }
}

fn show(s: &mut App, scene: Scene, narrow: bool) {
    storyboard(
        s,
        if narrow {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    let in_row = matches!(
        scene,
        Scene::Finding | Scene::Joining | Scene::BeingJoined | Scene::Done | Scene::ChoiceInRow
    );
    let (here, name) = if scene == Scene::Long {
        (
            "Workstation with an exceptionally long inventory name and a second equally long \
             descriptive name",
            "Server in the northern communications headquarters interoperability laboratory",
        )
    } else {
        ("laptop", "server")
    };
    *s.data.hub_commands = Some(true);
    let hub = if scene == Scene::PairFirst {
        (STUDIO, "studio")
    } else {
        (SERVER, name)
    };
    computers(s, here, name, hub);
    if in_row {
        // The account's own card, as the person would see it beside the row.
        s.panes.computers.storyboard = None;
        account::with(s, Account::Joined, SERVER);
        let pairing = &mut s.data.computer_pairing;
        let generation = pairing.begin(SERVER, name);
        pairing.change(generation, |session| {
            session.step = PairingStep::Paired {
                name: name.into(),
                typed: false,
                took_place_of: None,
            };
        });
    }
    open(s, in_row);
    let mut play = Play {
        s,
        held: Held::default(),
        seq: 0,
        now: 0.,
        ways: in_row.then(|| SERVER.into()).into_iter().collect(),
        name,
    };
    play.follow(0.);
    script(&mut play, scene);
    let held = play.held;
    *s.data.main_computer = held;
}

/// What the program has said by the time the picture is taken.
fn script(play: &mut Play<'_>, scene: Scene) {
    match scene {
        Scene::Finding | Scene::Reading | Scene::PairFirst => {}
        Scene::Joining | Scene::Done => {
            play.before(true);
            play.phase(
                "choosing_hub",
                "Choosing server as the main computer.".into(),
            );
            if scene == Scene::Done {
                play.say(json!({"type": "done", "text": "", "result": "arrived"}));
                play.end(0);
            }
        }
        Scene::BeingJoined => {
            play.before(true);
            let text = "Waiting for server to join this computer.";
            play.phase("waiting_to_be_joined", text.into());
        }
        Scene::ChoiceInRow | Scene::Choice | Scene::Long => {
            play.before(false);
            play.question(1, "confirm_join", json!([]));
            play.follow(30.);
        }
        Scene::Steps => {
            play.choose();
            play.phase("connecting", "Connecting to server.".into());
            play.phase("reading_report", "Finding out what comes along.".into());
            play.phase(
                "joining",
                "Joining server. CortexKit asks on this computer: \"Verify it’s you\".".into(),
            );
            let sentence = "Verify it’s you on this computer.";
            play.say(json!({"type": "prompt", "sentence": sentence}));
        }
        Scene::Asks | Scene::Waits => {
            play.choose();
            play.report();
            if scene == Scene::Waits {
                play.press(Action::NotNow);
                play.say(json!({"type": "not_now", "text": "", "changed": true}));
                play.end(0);
            }
        }
        Scene::Failed | Scene::FailedLater => {
            play.choose();
            let later = scene == Scene::FailedLater;
            let (code, sentence, next) = if later {
                (
                    "report_timeout",
                    "This computer uses server as its main computer now, but none of your other \
                     computers has let it in yet.",
                    "Check that server is awake and connected, then try again.",
                )
            } else {
                (
                    "computer_unavailable",
                    "server can’t be reached right now.",
                    "Check that it’s on and connected, then try again.",
                )
            };
            play.say(json!({
                "type": "failed", "code": code, "sentence": sentence, "next": next,
                "retry": true, "changed": later,
            }));
            play.end(1);
        }
        Scene::Settled => {
            play.choose();
            play.say(json!({
                "type": "done", "text": "", "result": "joined",
                "id_changes": [{
                    "kind": "agent_name", "agent_id": "a", "old_name": "Robin",
                    "new_name": "Robin-Home-2",
                }],
            }));
            play.end(0);
        }
    }
}

/// laptop, paired with server, whose main computer is `hub`.
fn computers(s: &mut App, here: &str, name: &str, hub: (&str, &str)) {
    if let Some(Ok(list)) = &mut s.data.computers.read {
        for computer in &mut list.devices {
            computer.name = name.into();
            computer.platform = "linux".into();
        }
        if hub.0 == STUDIO {
            list.devices.push(Candidate {
                fingerprint: STUDIO.into(),
                name: "studio".into(),
                platform: "macos".into(),
                state: "available".into(),
                online: None,
                last_seen_ms: None,
            });
        }
    }
    let Some(mut inventory) = s.data.computers.inventory.clone() else {
        return;
    };
    inventory.name = Some(here.into());
    for device in &mut inventory.devices {
        device.name = Some(name.into());
        device.platform = Some("linux".into());
        device.hub_conflict = Some(HubConflict {
            their_hub_fingerprint: hub.0.into(),
            their_hub_name: Some(hub.1.into()),
        });
        // What the paired computer may do here, in everyday words.
        for (share, label) in device.shares.iter_mut().flatten().zip([
            "Share rooms with this computer",
            "Use sign-ins and secrets saved here",
            "Move Fonsos to this computer",
        ]) {
            share.label = label.into();
        }
    }
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(inventory));
}

fn open(s: &mut App, row: bool) {
    let pane = s
        .shown_panes(crate::state::SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    let own = &mut s.windows.scene_mut().panes.computers;
    let pick = own.panes.entry(pane).or_default();
    pick.open = row.then(|| SERVER.into());
    pick.id = row.then(|| SERVER.into());
}
