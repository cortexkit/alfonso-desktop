//! Pictures of unpairing a computer that added phones and apps here, and of a
//! pairing that ended because a computer with the same ID is paired here. No input and no calls. Registered in `scene_table.rs`.

use alfonso_core::wire::computers::{Candidate, Device, DeviceEvent, RemotePairing, Share};
use alfonso_core::wire::pairing::{ALREADY_PAIRED, OldDevice, Step};

use super::super::{Storyboard, storyboard};
use super::Asking;
use crate::{state::App, views::Component};

const LAPTOP: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const OFFICE: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
const OLD_OFFICE: &str = "3be87f10c6da42950d1f8a37b4c26e09";
const PHONE: &str = "80b46baa117fd1cda07a7a0f1e07e5a5";
const APP: &str = "c1f2a90b7d3e4856b0a9d8c7e6f51423";
const OTHER: &str = "4a6de0b19c57f382e1d04b7a9f3c5268";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Scene {
    Asked,
    SignIns,
    /// Laptop is the person's main computer.
    AskedMain,
    /// Office is, and its Unpair is readied by a first press.
    ReadiedMain,
    Ticked,
    Long,
    DeviceStays,
    /// Office was set up again and is still paired here as it was before.
    OldKey,
    /// Office is a copy of Laptop, which is paired here.
    Copy,
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-unpair-added", |s| show(s, Scene::Asked)),
    ("computers-unpair-sign-ins", |s| show(s, Scene::SignIns)),
    ("computers-unpair-added-main", |s| show(s, Scene::AskedMain)),
    ("computers-unpair-main", |s| show(s, Scene::ReadiedMain)),
    ("computers-unpair-added-ticked", |s| show(s, Scene::Ticked)),
    ("computers-unpair-added-long", |s| show(s, Scene::Long)),
    ("computers-unpair-added-failed", |s| {
        show(s, Scene::DeviceStays)
    }),
    ("computers-pair-old-key", |s| show(s, Scene::OldKey)),
    ("computers-pair-copy", |s| show(s, Scene::Copy)),
];

fn device(id: &str, name: &str, class: &str, platform: &str) -> Device {
    Device {
        fingerprint: id.into(),
        name: Some(name.into()),
        platform: Some(platform.into()),
        class: class.into(),
        trust: Some("verified".into()),
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    }
}

/// The computers and devices the pictures share: this computer is Studio,
/// Laptop added a phone and its own Alfonso here, and Office added nothing.
fn show(s: &mut App, scene: Scene) {
    storyboard(s, Storyboard::Rest);
    let long = scene == Scene::Long;
    let named = |name: &str| {
        if long {
            format!(
                "{name} in the northern communications headquarters interoperability laboratory"
            )
        } else {
            name.to_owned()
        }
    };
    let row = |id: &str, name: String, platform: &str, state: &str| Candidate {
        fingerprint: id.into(),
        name,
        platform: platform.into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    };
    let unpaired = scene == Scene::DeviceStays;
    let old_key = scene == Scene::OldKey;
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices = vec![row(
            LAPTOP,
            named("Laptop"),
            "macos",
            if unpaired { "available" } else { "paired" },
        )];
        if old_key {
            list.devices
                .push(row(OLD_OFFICE, "Office".into(), "macos", "paired"));
            list.devices
                .push(row(OFFICE, "Office".into(), "macos", "available"));
        } else {
            let state = if scene == Scene::Copy {
                "available"
            } else {
                "paired"
            };
            list.devices
                .push(row(OFFICE, "Office".into(), "macos", state));
        }
    }
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory.name = Some("Studio".into());
        let mut laptop = device(LAPTOP, "Laptop", "computer", "macos");
        laptop.shares = Some(vec![Share {
            module: "claustrum".into(),
            share: "vault".into(),
            label: "Use sign-ins and secrets saved here".into(),
            enabled: true,
            needs_review: false,
        }]);
        laptop.remote_pairing = Some(RemotePairing {
            confirm_classes: vec!["phone".into(), "app".into()],
            confirmed_devices: vec![PHONE.into(), APP.into()],
        });
        let mut office = device(
            if old_key { OLD_OFFICE } else { OFFICE },
            "Office",
            "computer",
            "macos",
        );
        if old_key {
            office.tunnel = "closed:not_running".into();
        }
        let phone = device(PHONE, &named("Casey\u{2019}s phone"), "phone", "ios");
        let app = device(APP, &named("Alfonso on Laptop"), "app", "macos");
        let other = device(OTHER, "Sam\u{2019}s phone", "phone", "android");
        inventory.devices = if unpaired {
            vec![office, phone, other]
        } else {
            vec![laptop, office, phone, app, other]
        };
        inventory.hub = match scene {
            Scene::AskedMain => Some(LAPTOP.into()),
            Scene::ReadiedMain => Some(OFFICE.into()),
            _ => None,
        };
        if scene == Scene::Copy {
            inventory
                .devices
                .retain(|device| device.fingerprint != OFFICE);
        }
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
    if scene == Scene::SignIns {
        sign_ins(s);
    }
    let pane = s
        .shown_panes(crate::state::SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    let own = &mut s.windows.scene_mut().panes.computers;
    let pick = own.panes.entry(pane).or_default();
    match scene {
        Scene::SignIns => {
            pick.id = Some(OFFICE.into());
            pick.open = Some(OFFICE.into());
            pick.unpair = Some(Asking::resting(OFFICE));
        }
        Scene::ReadiedMain => {
            pick.id = Some(OFFICE.into());
            pick.open = Some(OFFICE.into());
            pick.armed = Some((OFFICE.into(), 5.));
        }
        Scene::Asked | Scene::AskedMain | Scene::Ticked | Scene::Long => {
            pick.id = Some(LAPTOP.into());
            pick.open = Some(LAPTOP.into());
            pick.unpair = Some(Asking {
                computer: LAPTOP.into(),
                ticked: match scene {
                    Scene::Ticked => vec![PHONE.into(), APP.into()],
                    Scene::Long => vec![PHONE.into()],
                    _ => Vec::new(),
                },
                sent: false,
            });
        }
        Scene::DeviceStays => {
            s.data.computers.added_failed = vec![(
                PHONE.into(),
                "Unpairing did not finish. Nothing changed.".into(),
            )];
        }
        Scene::OldKey | Scene::Copy => {
            let (name, fingerprint) = if old_key {
                ("Office", OLD_OFFICE)
            } else {
                ("Laptop", LAPTOP)
            };
            pick.id = Some(OFFICE.into());
            pick.open = Some(OFFICE.into());
            let pairing = &mut s.data.computer_pairing;
            let generation = pairing.begin(OFFICE, "Office");
            pairing.change(generation, |session| {
                session.window = Some(4294967297);
                session.step = Step::Failed {
                    reason: ALREADY_PAIRED.into(),
                    old_device: Some(OldDevice {
                        name: name.into(),
                        fingerprint: fingerprint.into(),
                    }),
                };
            });
        }
    }
}

fn sign_ins(s: &mut App) {
    use crate::panes::sign_ins::scenes::outside::{account, hold_overview, hold_rows};
    use serde_json::json;

    let names = [("oauth:linear", "Linear"), ("oauth:notion", "Notion")];
    hold_rows(
        s,
        names
            .into_iter()
            .map(|(id, name)| {
                let mut row = account(id, name, "ada@example.com");
                row["home_computer"] = json!(format!("fed-computer:{OFFICE}"));
                row
            })
            .collect(),
    );
    hold_overview(s, |body| {
        body["connections"] = json!(names.map(|(id, name)| json!({
            "connection_id": name, "credential": id, "state": "active"
        })));
    });
}
