//! Pictures of the cards about the hub at the top of the Computers place,
//! with no input and no calls: the example computers of the Computers
//! sample scenes (mac-garden, paired with Test VM), with the faults
//! Callosum's devices reply names, wide and narrow. Registered in
//! `scene_table.rs`.

use alfonso_core::wire::computers::{Candidate, DeviceEvent, HubConflict, UnpairedHub};
use alfonso_core::wire::pairing::Step;

use super::super::{Storyboard, storyboard};
use crate::{state::App, views::Component};

/// Test VM's pairing id in the sample scenes.
const TEST_VM: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
/// The hub the other computers use, as Callosum's recorded reply names it.
const WORKSHOP: &str = "4113d54b0b611294b7f595b691c9db54";
/// A hub this computer knows no name for.
const THIRD: &str = "9c0ffee5d2a84b17e63f0a1c58b2d470";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    /// Test VM uses its own hub.
    Conflict,
    /// Test VM uses the hub of a computer this one doesn't know.
    Third,
    /// Test VM uses its own hub, and this computer's CortexKit has no
    /// `ck hub join` yet.
    NotYet,
    /// The other computers use Workshop, which this one isn't paired with.
    Unpaired,
    Both,
    /// A pairing with Workshop under way, its row open.
    Pairing,
    /// Both cards, with long names everywhere a name goes.
    Long,
}

/// The cards about the hub, registered in `scene_table.rs`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-hub-conflict", |s| {
        show(s, Scene::Conflict, false)
    }),
    ("computers-hub-conflict-narrow", |s| {
        show(s, Scene::Conflict, true)
    }),
    ("computers-hub-third", |s| show(s, Scene::Third, false)),
    ("computers-hub-third-narrow", |s| {
        show(s, Scene::Third, true)
    }),
    ("computers-hub-not-yet", |s| show(s, Scene::NotYet, false)),
    ("computers-hub-not-yet-narrow", |s| {
        show(s, Scene::NotYet, true)
    }),
    ("computers-hub-unpaired", |s| {
        show(s, Scene::Unpaired, false)
    }),
    ("computers-hub-unpaired-narrow", |s| {
        show(s, Scene::Unpaired, true)
    }),
    ("computers-hub-both", |s| show(s, Scene::Both, false)),
    ("computers-hub-both-narrow", |s| show(s, Scene::Both, true)),
    ("computers-hub-pairing", |s| show(s, Scene::Pairing, false)),
    ("computers-hub-long", |s| show(s, Scene::Long, true)),
];

fn show(s: &mut App, scene: Scene, narrow: bool) {
    storyboard(
        s,
        if narrow {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    let long = scene == Scene::Long;
    let conflict = matches!(
        scene,
        Scene::Conflict | Scene::Third | Scene::NotYet | Scene::Both | Scene::Long
    );
    let unpaired = matches!(
        scene,
        Scene::Unpaired | Scene::Both | Scene::Pairing | Scene::Long
    );
    let (here, other, hub) = if long {
        (
            "Workstation with an exceptionally long inventory name and a second equally long \
             descriptive name",
            "Test VM in the northern communications headquarters interoperability laboratory",
            "Workshop in the northern communications headquarters interoperability laboratory",
        )
    } else {
        ("mac-garden", "Test VM", "Workshop")
    };
    *s.data.hub_commands = Some(scene != Scene::NotYet);
    // The cards with the two commands stand where `ck` can't be asked from
    // the app yet.
    s.data.main_computer.is_too_old();
    if let Some(Ok(list)) = &mut s.data.computers.read {
        for computer in &mut list.devices {
            computer.name = other.into();
        }
        if unpaired {
            list.devices.push(Candidate {
                fingerprint: WORKSHOP.into(),
                name: hub.into(),
                platform: "linux".into(),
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
    if unpaired {
        inventory.unpaired_hub = Some(UnpairedHub {
            fingerprint: WORKSHOP.into(),
            name: hub.into(),
            reason: None,
        });
    }
    for device in &mut inventory.devices {
        device.name = Some(other.into());
        if conflict {
            let third = scene == Scene::Third;
            device.hub_conflict = Some(HubConflict {
                their_hub_fingerprint: if third { THIRD } else { TEST_VM }.into(),
                their_hub_name: (!third).then(|| other.into()),
            });
        }
    }
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(inventory));
    let pane = s
        .shown_panes(crate::state::SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    // The cards sit above the rows, which these pictures show closed, but
    // for the hub's row while pairing with it.
    let pairing = scene == Scene::Pairing;
    let pick = s
        .windows
        .scene_mut()
        .panes
        .computers
        .panes
        .entry(pane)
        .or_default();
    pick.open = pairing.then(|| WORKSHOP.into());
    pick.id = pairing.then(|| WORKSHOP.into());
    if pairing {
        let now = s.model.now;
        let pairing = &mut s.data.computer_pairing;
        let generation = pairing.begin(WORKSHOP, hub);
        pairing.change(generation, |session| {
            session.window = Some(4294967297);
            session.expires_at = Some(now + 292_000);
            session.step = Step::Waiting {
                peer_still_paired: false,
            };
        });
    }
}
