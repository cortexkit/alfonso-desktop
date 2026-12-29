//! Pictures of choosing a new main computer, state by state, with no input
//! and no program: Laptop, paired with Studio and with Attic, which is off,
//! after Workshop was removed from the account. Registered in
//! `scene_table.rs`.

use alfonso_core::setup::hub_move::{End, Offline};
use alfonso_core::wire::computers::{
    Candidate, Candidates, Device, DeviceEvent, Inventory, UnpairedHub,
};

use super::super::{Storyboard, storyboard};
use crate::{state::App, views::Component};

/// The paired computer of the Computers sample scenes, called Studio here.
pub(crate) const STUDIO: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
pub(crate) const ATTIC: &str = "8f27c1e0a3d5496bb7204ce91d6a3f58";
const WORKSHOP: &str = "4113d54b0b611294b7f595b691c9db54";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Choose,
    Running,
    Done,
    GoesOn,
    Failed,
    NotKnown,
    Long,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-new-main", |s| show(s, Scene::Choose, false)),
    ("computers-new-main-narrow", |s| {
        show(s, Scene::Choose, true)
    }),
    ("computers-new-main-running", |s| {
        show(s, Scene::Running, false)
    }),
    ("computers-new-main-done", |s| show(s, Scene::Done, false)),
    ("computers-new-main-goes-on", |s| {
        show(s, Scene::GoesOn, false)
    }),
    ("computers-new-main-failed", |s| {
        show(s, Scene::Failed, false)
    }),
    ("computers-new-main-not-known", |s| {
        show(s, Scene::NotKnown, false)
    }),
    ("computers-new-main-long", |s| show(s, Scene::Long, true)),
];

/// Laptop, paired with Studio and with Attic, which is off, as this page's
/// pictures show a person's computers. `change` adds what Connected Devices
/// says beside that.
pub(crate) fn household(s: &mut App, narrow: bool, change: impl FnOnce(&mut Inventory)) {
    storyboard(
        s,
        if narrow {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    let paired = [
        (STUDIO, "Studio", "macos", "established"),
        (ATTIC, "Attic", "linux", "closed:not_running"),
    ];
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: paired
                .map(|(id, name, platform, _)| Candidate {
                    fingerprint: id.into(),
                    name: name.into(),
                    platform: platform.into(),
                    state: "paired".into(),
                    online: None,
                    last_seen_ms: None,
                })
                .into(),
        },
        Vec::new(),
    )));
    let mut inventory = Inventory {
        fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
        name: Some("Laptop".into()),
        devices: paired
            .map(|(id, name, platform, tunnel)| Device {
                fingerprint: id.into(),
                name: Some(name.into()),
                platform: Some(platform.into()),
                class: "computer".into(),
                trust: Some("verified".into()),
                tunnel: tunnel.into(),
                shares: Some(Vec::new()),
                ..Device::default()
            })
            .into(),
        ..Inventory::default()
    };
    change(&mut inventory);
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(inventory));
    let pane = pane(s);
    let own = &mut s.windows.scene_mut().panes.computers;
    let pick = own.panes.entry(pane).or_default();
    pick.open = None;
    pick.id = None;
}

pub(crate) fn pane(s: &App) -> u64 {
    s.shown_panes(crate::state::SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0
}

fn show(s: &mut App, scene: Scene, narrow: bool) {
    let long = scene == Scene::Long;
    household(s, narrow, |inventory| {
        inventory.unpaired_hub = Some(UnpairedHub {
            fingerprint: WORKSHOP.into(),
            name: if long {
                "Workshop in the northern communications headquarters interoperability laboratory"
            } else {
                "Workshop"
            }
            .into(),
            reason: Some("removed".into()),
        });
        if long {
            inventory.name = Some(
                "Workstation with an exceptionally long inventory name and a second equally \
                 long descriptive name"
                    .into(),
            );
            inventory.devices[1].name = Some(
                "Attic machine with an exceptionally long inventory name and a second one".into(),
            );
        }
    });
    let data = &mut s.data;
    if matches!(scene, Scene::Choose | Scene::Long) {
        return;
    }
    let number = data
        .hub_move
        .start(&data.computers, STUDIO)
        .expect("the card offers Studio");
    let offline = vec![Offline {
        fingerprint: ATTIC.into(),
        name: Some("Attic".into()),
    }];
    let end = match scene {
        Scene::Done => End::Done { offline },
        Scene::GoesOn => End::GoesOn { offline },
        Scene::Failed => End::Failed {
            why: Some("The target is unavailable. Try again when it reconnects.".into()),
        },
        Scene::NotKnown => End::Unknown,
        Scene::Choose | Scene::Running | Scene::Long => return,
    };
    data.hub_move.ended(number, end);
    if matches!(scene, Scene::Done | Scene::GoesOn) {
        // Connected Devices names the new one since the person confirmed.
        let mut inventory = data.computers.inventory.clone().expect("the household");
        inventory.unpaired_hub = None;
        inventory.hub = Some(STUDIO.into());
        data.computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
}
