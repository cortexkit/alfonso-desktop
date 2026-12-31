//! Pictures of pairing this computer with another, step by step, with no
//! input and no calls: the sample computers with Build box, which the
//! account lists as one this computer can pair with. Registered in
//! `scene_table.rs`.

use alfonso_core::panes::computers::together::{Along, KeyAlong};
use alfonso_core::wire::computers::{self, Candidate, Device, DeviceEvent, Share};
use alfonso_core::wire::pairing::{OldDevice, REPLACEMENT_CHANGED, Step};
use serde_json::Value;

use super::super::{Storyboard, storyboard};
use crate::{state::App, views::Component};

/// Build box's pairing id, as the pictures show it.
const BOX: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Unpaired,
    NothingAutomatic,
    Waiting,
    Connecting,
    PeerStillPaired,
    Code,
    Replace,
    ReplaceRefused,
    Replaced,
    /// This app goes along with "They match".
    CodeWithApp,
    /// The same answer can let the other computer add computers here.
    CodeWithBoth,
    /// The person ticked that.
    CodeWithBothTicked,
    /// The same with long names in a narrow pane.
    CodeWithBothLong,
    PeerMatched,
    Confirming,
    Refused,
    Paired,
    PairedLong,
    Ended,
    Narrow,
    Long,
    LongEnded,
}

/// The sample computers with Build box just paired, its row open: what
/// follows is drawn there. Gives its pairing id.
pub(in crate::panes::computers) fn paired_box(s: &mut App, long: bool) -> &'static str {
    show(
        s,
        if long {
            Scene::PairedLong
        } else {
            Scene::Paired
        },
    );
    BOX
}

/// The steps of pairing, registered in `scene_table.rs`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-pair-unpaired", |s| show(s, Scene::Unpaired)),
    ("computers-pair-unpaired-offline", |s| {
        super::super::scenes::unpaired_scene(s);
        let last_seen = s.model.now - 3_600_000;
        if let Some(Ok(list)) = &mut s.data.computers.read
            && let Some(computer) = list.devices.iter_mut().find(|c| c.name == "Build box")
        {
            computer.online = Some(false);
            computer.last_seen_ms = Some(last_seen);
        }
    }),
    ("computers-pair-again", |s| {
        super::super::scenes::unpaired_scene(s);
        let listed = (s.data.computers.read.as_ref())
            .and_then(|read| read.as_ref().ok())
            .and_then(|list| list.devices.iter().find(|one| one.name == "Build box"));
        let old = Device {
            fingerprint: listed.expect("the recorded computer").fingerprint.clone(),
            name: Some("Build box".into()),
            platform: Some("linux".into()),
            class: "computer".into(),
            trust: Some("suspended".into()),
            tunnel: "closed:fed_suspended".into(),
            ..Device::default()
        };
        if let Some(mut inventory) = s.data.computers.inventory.clone() {
            inventory.devices.push(old);
            s.data
                .computers
                .apply_devices(DeviceEvent::Snapshot(inventory));
        }
    }),
    ("computers-pair-nothing-automatic", |s| {
        show(s, Scene::NothingAutomatic)
    }),
    ("computers-pair-waiting", |s| show(s, Scene::Waiting)),
    ("computers-pair-connecting", |s| show(s, Scene::Connecting)),
    ("computers-pair-peer-still-paired", |s| {
        show(s, Scene::PeerStillPaired)
    }),
    ("computers-pair-code", |s| show(s, Scene::Code)),
    ("computers-pair-replace", |s| replacement(s, Scene::Replace)),
    ("computers-pair-replace-refused", |s| {
        replacement(s, Scene::ReplaceRefused)
    }),
    ("computers-pair-replaced", |s| {
        replacement(s, Scene::Replaced)
    }),
    ("computers-pair-code-with-app", |s| {
        show(s, Scene::CodeWithApp)
    }),
    ("computers-pair-code-with-both", |s| {
        show(s, Scene::CodeWithBoth)
    }),
    ("computers-pair-code-with-both-ticked", |s| {
        show(s, Scene::CodeWithBothTicked)
    }),
    ("computers-pair-code-with-both-long", |s| {
        show(s, Scene::CodeWithBothLong)
    }),
    ("computers-pair-peer-matched", |s| {
        show(s, Scene::PeerMatched)
    }),
    ("computers-pair-confirming", |s| show(s, Scene::Confirming)),
    ("computers-pair-refused", |s| show(s, Scene::Refused)),
    ("computers-pair-paired", |s| show(s, Scene::Paired)),
    ("computers-pair-ended", |s| show(s, Scene::Ended)),
    ("computers-pair-narrow", |s| show(s, Scene::Narrow)),
    ("computers-pair-long", |s| show(s, Scene::Long)),
    ("computers-pair-long-ended", |s| show(s, Scene::LongEnded)),
    ("computers-pair-online-list", |s| {
        online_list(s, false, false)
    }),
    ("computers-pair-online-list-long", |s| {
        online_list(s, true, true)
    }),
    ("computers-pair-host-names", host_names),
    ("computers-namesakes", |s| namesakes(s, false)),
    ("computers-namesakes-narrow", |s| namesakes(s, true)),
    ("computers-pair-waiting-offline", |s| {
        waiting_online(s, false, false)
    }),
    ("computers-pair-waiting-online", |s| {
        waiting_online(s, true, false)
    }),
    ("computers-pair-waiting-offline-long", |s| {
        waiting_online(s, false, true)
    }),
];

fn replacement(s: &mut App, scene: Scene) {
    show(s, scene);
    s.pick_theme(alfonso_core::appearance::Theme::Light);
}

/// Callosum's recorded list of computers `id`, with what pairing turns on.
fn recorded_list(id: &str) -> computers::Candidates {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/computer-pairing-ops-v12/cases.json"
    ))
    .expect("pinned pairing cases");
    let case = cases["cases"]
        .as_array()
        .and_then(|cases| cases.iter().find(|case| case["id"] == id))
        .expect("pinned list of computers");
    let bytes = serde_json::to_vec(&case["reply"]).expect("a bare Callosum reply");
    computers::list_reply(&bytes)
        .expect("a list of computers this app reads")
        .0
}

fn show(s: &mut App, scene: Scene) {
    let narrow = matches!(scene, Scene::Narrow | Scene::CodeWithBothLong);
    storyboard(
        s,
        if narrow {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    let long = matches!(
        scene,
        Scene::Long | Scene::LongEnded | Scene::PairedLong | Scene::CodeWithBothLong
    );
    let name = if scene == Scene::PeerStillPaired {
        "Studio"
    } else if long {
        "Build box in the northern communications headquarters interoperability laboratory"
    } else {
        "Build box"
    };
    if long && let Some(inventory) = s.data.computers.inventory.as_mut() {
        inventory.name = Some(
            "Workstation with an exceptionally long inventory name and a second equally long \
             descriptive name"
                .into(),
        );
    }
    let paired = matches!(scene, Scene::Paired | Scene::PairedLong | Scene::Replaced);
    let automatic = recorded_list(if scene == Scene::NothingAutomatic {
        "candidates_no_automatic_shares"
    } else {
        "candidates_synced"
    })
    .automatic_shares;
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.automatic_shares = automatic;
        list.devices.push(Candidate {
            fingerprint: BOX.into(),
            name: name.into(),
            platform: "linux".into(),
            state: if paired { "paired" } else { "available" }.into(),
            online: None,
            last_seen_ms: None,
        });
    }
    if paired && let Some(mut inventory) = s.data.computers.inventory.clone() {
        // What pairing turned on, as Build box's own switches name it.
        let share = |module: &str, share: &str, label: &str, enabled| Share {
            module: module.into(),
            share: share.into(),
            label: label.into(),
            enabled,
            needs_review: false,
        };
        inventory.devices.push(Device {
            fingerprint: BOX.into(),
            name: Some(name.into()),
            platform: Some("linux".into()),
            class: "computer".into(),
            trust: None,
            tunnel: "established".into(),
            carrier: None,
            last_seen: None,
            shares: Some(vec![
                share(
                    "claustrum",
                    "vault",
                    "Use sign-ins and secrets saved here",
                    true,
                ),
                share("ckbus", "hub", "Join this message hub", true),
                share(
                    "entorhinal",
                    "hub-move",
                    "Check this computer during a hub move",
                    false,
                ),
            ]),
            remote_pairing: None,
            vault_held: None,
            pairing_release_build: None,
            proof: None,
            hub_conflict: None,
            ..Device::default()
        });
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
    let pane = s
        .shown_panes(crate::state::SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    s.windows
        .scene_mut()
        .panes
        .computers
        .panes
        .entry(pane)
        .or_default()
        .open = Some(BOX.into());
    if matches!(scene, Scene::Unpaired | Scene::NothingAutomatic) {
        return;
    }
    let ticked = match scene {
        Scene::CodeWithBoth => Some(false),
        Scene::CodeWithBothTicked | Scene::CodeWithBothLong => Some(true),
        _ => None,
    };
    if ticked.is_some() || scene == Scene::CodeWithApp {
        // The account stands in for itself: only an app in it goes along.
        s.panes.computers.storyboard = None;
        super::super::desktop::scenes::joined(s);
        s.panes.computers.together.scene = Some(Along {
            device_key: String::new(),
            approval: Some(KeyAlong::ToMake),
            computers: ticked,
        });
    }
    let now = s.model.now;
    let old = || OldDevice {
        name: "Quince house".into(),
        fingerprint: "9f72ea0cf49536e3c66c787f705186df".into(),
    };
    let code = |peer_confirmed, left: i64| Step::Code {
        code: "482 913".into(),
        confirm_by: now + left,
        peer_confirmed,
        takes_place_of: (scene == Scene::Replace).then(old),
    };
    let pairing = &mut s.data.computer_pairing;
    let generation = pairing.begin(BOX, name);
    pairing.change(generation, |session| {
        session.window = Some(4294967297);
        session.expires_at = Some(now + 292_000);
        session.step = match scene {
            Scene::Waiting | Scene::Long | Scene::PeerStillPaired => Step::Waiting {
                peer_still_paired: scene == Scene::PeerStillPaired,
            },
            Scene::Connecting => Step::Connecting {
                peer_still_paired: false,
            },
            Scene::Code
            | Scene::Replace
            | Scene::CodeWithApp
            | Scene::CodeWithBoth
            | Scene::CodeWithBothTicked
            | Scene::CodeWithBothLong
            | Scene::Narrow
            | Scene::Confirming => code(false, 118_000),
            Scene::PeerMatched => code(true, 101_000),
            Scene::Refused | Scene::ReplaceRefused => code(false, 74_000),
            Scene::Paired | Scene::PairedLong | Scene::Replaced => Step::Paired {
                name: name.into(),
                typed: false,
                took_place_of: (scene == Scene::Replaced).then(old),
            },
            Scene::Ended | Scene::LongEnded => Step::Declined { here: false },
            Scene::Unpaired | Scene::NothingAutomatic => Step::Opening,
        };
        session.confirming = scene == Scene::Confirming;
        session.refusal = match scene {
            Scene::Refused => Some("The code is no longer waiting for an answer.".into()),
            Scene::ReplaceRefused => Some(REPLACEMENT_CHANGED.into()),
            _ => None,
        };
    });
}

/// The computers list with an unpaired computer offline with a last-seen
/// date, offline without one, online and not known, beside a paired
/// computer, drawn from the sample computer list with no input and no
/// calls. `long` puts long names in a narrow pane to check that summaries
/// give way.
fn online_list(s: &mut App, narrow: bool, long: bool) {
    storyboard(
        s,
        if narrow {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    s.model.now = 1_800_000_000_000;
    let now = s.model.now;
    const DAY: i64 = 86_400_000;
    const OFFICE: &str = "9f72ea0cf49536e3c66c787f705186df";
    const STUDIO: &str = "84126d0dd850199be29021aadbaee68c";
    const SERVER: &str = "02d449a31fbb267c8f352e9968a79e3e";
    const BUILD: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
    const SPARE: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
    const OLD: &str = "deb0e38ced1e41de6f92e70e80c418d2";
    let row = |fingerprint: &str, name: &str, platform: &str, state: &str, online, last_seen_ms| {
        Candidate {
            fingerprint: fingerprint.into(),
            name: name.into(),
            platform: platform.into(),
            state: state.into(),
            online,
            last_seen_ms,
        }
    };
    let studio = if long {
        "Studio PC in the northern communications headquarters interoperability laboratory"
    } else {
        "Studio PC"
    };
    s.data.computers.apply_read(Ok((
        computers::Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![
                row(OFFICE, "Office Mac", "macos", "paired", None, None),
                row(
                    STUDIO,
                    studio,
                    "windows",
                    "available",
                    Some(false),
                    Some(now - 3 * DAY),
                ),
                row(
                    SERVER,
                    "Rack server",
                    "linux",
                    "available",
                    Some(false),
                    None,
                ),
                row(BUILD, "Build box", "linux", "available", Some(true), None),
                row(SPARE, "Spare Mac", "macos", "available", None, None),
                row(OLD, "Old laptop", "windows", "unavailable", None, None),
            ],
        },
        Vec::new(),
    )));
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory.name = Some(if long {
            "Workstation with an exceptionally long inventory name and a second equally long descriptive name"
        } else {
            "This Mac"
        }
        .into());
        inventory.devices = vec![Device {
            fingerprint: OFFICE.into(),
            name: Some("Office Mac".into()),
            platform: Some("macos".into()),
            class: "computer".into(),
            trust: Some("verified".into()),
            tunnel: "established".into(),
            carrier: None,
            last_seen: None,
            shares: Some(Vec::new()),
            remote_pairing: None,
            vault_held: None,
            pairing_release_build: None,
            proof: None,
            hub_conflict: None,
            ..Device::default()
        }];
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
}

fn list(s: &mut App) -> &mut Vec<Candidate> {
    let read = s.data.computers.read.as_mut().expect("a list");
    &mut read.as_mut().expect("a list that was read").devices
}

/// This computer, a paired one and two more of the account that all have one
/// name, beside two host names with the same first part. One of the four was
/// removed from the account. `narrow` gives the four a long name in a narrow
/// pane, where only the name may give way.
fn namesakes(s: &mut App, narrow: bool) {
    online_list(s, narrow, false);
    let name = if narrow {
        "MacBook Pro on the long table by the window of the northern reading room"
    } else {
        "MacBook Pro"
    };
    let rows = list(s);
    let names = [
        name,
        name,
        "gate.us-central1-a.c.example.internal",
        "gate.us-east4-b.c.example.internal",
        "Studio",
        name,
    ];
    for (row, name) in rows.iter_mut().zip(names) {
        row.name = name.into();
    }
    let inventory = s.data.computers.inventory.as_mut().expect("an inventory");
    inventory.name = Some(name.into());
    inventory.devices[0].name = Some(name.into());
}

fn host_names(s: &mut App) {
    online_list(s, false, false);
    let rows = &mut s
        .data
        .computers
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap()
        .devices;
    for (row, name) in rows.iter_mut().zip([
        "build.zone-west.a.example.internal",
        "build.zone-west.b.example.internal",
        "build.zone-east.a.example.internal",
        "runner.zone-east.a.example.internal",
        "studio.v2",
        "192.0.2.17",
    ]) {
        row.name = name.into();
    }
    rows[1].last_seen_ms = Some(s.model.now - 3_600_000);
    let open = rows[1].fingerprint.clone();
    let paired = rows[0].name.clone();
    let inventory = s.data.computers.inventory.as_mut().expect("an inventory");
    inventory.devices[0].name = Some(paired);
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    s.windows
        .scene_mut()
        .panes
        .computers
        .panes
        .entry(pane)
        .or_default()
        .open = Some(open);
}

/// The waiting strip of a computer called `server` whose `online` member is
/// `online`, with no input and no calls. `long` uses a long name in a narrow
/// pane so the title's wrapping can be checked.
fn waiting_online(s: &mut App, online: bool, long: bool) {
    if long {
        storyboard(s, Storyboard::Narrow);
    } else {
        crate::live_computers_scene(s);
    }
    s.model.now = 1_800_000_000_000;
    let now = s.model.now;
    let name = if long {
        "server in the northern communications headquarters interoperability laboratory"
    } else {
        "server"
    };
    let mut target = BOX.to_owned();
    if let Some(Ok(list)) = &mut s.data.computers.read {
        match list.devices.iter_mut().find(|c| c.name == "Build box") {
            Some(computer) => {
                target = computer.fingerprint.clone();
                computer.name = name.into();
                computer.online = Some(online);
                computer.last_seen_ms = None;
            }
            None => list.devices.push(Candidate {
                fingerprint: target.clone(),
                name: name.into(),
                platform: "linux".into(),
                state: "available".into(),
                online: Some(online),
                last_seen_ms: None,
            }),
        }
    }
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    s.windows
        .scene_mut()
        .panes
        .computers
        .panes
        .entry(pane)
        .or_default()
        .open = Some(target.clone());
    let pairing = &mut s.data.computer_pairing;
    let generation = pairing.begin(&target, name);
    pairing.change(generation, |session| {
        session.window = Some(4294967297);
        session.expires_at = Some(now + 292_000);
        session.step = Step::Waiting {
            peer_still_paired: false,
        };
    });
}
