//! Invented devices and replies drawn without a connection or a writable gate.

use super::super::{Storyboard, storyboard};
use super::*;
use alfonso_core::wire::computers::{Candidate, Device as Paired, DeviceEvent};
use serde_json::{Value, json};

pub(super) const LAPTOP: &str = "8a83665f3798727f14f92ad0e6c99fda";
const OFFICE: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
const PHONE: &str = "80b46baa117fd1cda07a7a0f1e07e5a5";
const ID: &str = "00000000000000000000000000000001";
const NAME: &str = "Anna’s laptop";
const LONG: &str =
    "Anna’s laboratory computer in the northern communications headquarters interoperability room";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("remove-computer-row", |s| {
        page(s, NAME);
        open_row(s, LAPTOP);
    }),
    ("remove-computer-question", |s| question(s, NAME)),
    ("remove-computer-question-leaves-backup", |s| {
        question(s, NAME);
        let window = s.windows.first_id();
        opened_mut(s, window).unwrap().leaves_backup = true;
    }),
    ("remove-computer-sign-in", |s| {
        step(s, "browser_waiting_without_url", false, NAME)
    }),
    ("remove-computer-approval", |s| {
        step(s, "review_paired_with_links", false, NAME)
    }),
    ("remove-computer-removed", |s| {
        step(s, "removed", true, NAME);
        sample_checklist(s, NAME);
    }),
    ("remove-computer-keys-to-change", |s| {
        step(s, "removed", true, NAME);
        sample_checklist(s, NAME);
        let window = s.windows.first_id();
        opened_mut(s, window).unwrap().checklist = Some(ID.into());
    }),
    ("remove-computer-unconfirmed", |s| {
        step(s, "unconfirmed", false, NAME)
    }),
    ("remove-computer-half", |s| {
        step(s, "removed_connection", true, NAME)
    }),
    ("remove-phone-unpair-question", |s| {
        page(s, NAME);
        open_row(s, PHONE);
        let phone = Device {
            fingerprint: PHONE.into(),
            name: "Ada’s phone".into(),
            kind: Kind::Phone,
            fonsos: Vec::new(),
        };
        let mut opened = Opened::new(phone, Way::GitHub, true, None);
        opened.unpair_phone = true;
        s.open_dialog(
            s.windows.first_id(),
            Dialog::AccountRemoval(Box::new(opened)),
        );
    }),
    ("remove-computer-closed-result", |s| {
        page(s, NAME);
        gone(s);
        hold(s, "removed", NAME);
    }),
    ("remove-computer-question-long", |s| question(s, LONG)),
    ("remove-computer-approval-long", |s| {
        step(s, "review_paired_with_links", false, LONG)
    }),
];

pub(super) fn page(s: &mut App, name: &str) {
    storyboard(s, Storyboard::Joined);
    source::offer(&mut s.data, Some(1));
    let row = |id: &str, name: &str, platform: &str| Candidate {
        fingerprint: id.into(),
        name: name.into(),
        platform: platform.into(),
        state: "paired".into(),
        online: None,
        last_seen_ms: None,
    };
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices = vec![row(LAPTOP, name, "macos"), row(OFFICE, "Office", "linux")];
    }
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        let paired = |id: &str, name: &str, class: &str, platform: &str| Paired {
            fingerprint: id.into(),
            name: Some(name.into()),
            class: class.into(),
            platform: Some(platform.into()),
            trust: Some("verified".into()),
            tunnel: "established".into(),
            ..Paired::default()
        };
        inventory.name = Some("Studio".into());
        inventory.devices = vec![
            paired(LAPTOP, name, "computer", "macos"),
            paired(OFFICE, "Office", "computer", "linux"),
            paired(PHONE, "Ada’s phone", "phone", "ios"),
        ];
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
}

pub(super) fn open_row(s: &mut App, id: &str) {
    let window = s.windows.first_id();
    let pane = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Computers)
        .unwrap()
        .0;
    let own = &mut s.windows.get_mut(window).panes.computers;
    let pick = own.panes.entry(pane).or_default();
    pick.id = Some(id.into());
    pick.open = Some(id.into());
}

fn gone(s: &mut App) {
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices.retain(|device| device.fingerprint != LAPTOP);
    }
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory
            .devices
            .retain(|device| device.fingerprint != LAPTOP);
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
}

fn device(name: &str) -> Device {
    Device {
        fingerprint: LAPTOP.into(),
        kind: Kind::Computer,
        name: name.into(),
        fonsos: vec!["Cedar".into(), "Mae".into()],
    }
}

pub(super) fn question(s: &mut App, name: &str) {
    page(s, name);
    open_row(s, LAPTOP);
    let mut opened = Opened::new(device(name), Way::GitHub, true, None);
    opened.sample_messages = vec![words::Notice {
        to: "Cedar".into(),
        words: "The bridge is closed until Friday, so …".into(),
    }];
    s.open_dialog(
        s.windows.first_id(),
        Dialog::AccountRemoval(Box::new(opened)),
    );
}

fn sample_checklist(s: &mut App, name: &str) {
    use alfonso_core::panes::computers::removal::flow::checklist::Checklist;
    let rows = [
        (
            "credential",
            "Claude",
            "account",
            Some("oauth:anthropic"),
            Some("anthropic"),
        ),
        (
            "credential",
            "OpenAI",
            "api_key",
            Some("apikey:openai:build"),
            Some("openai"),
        ),
        ("secret", "Studio backup", "local_program", None, None),
        ("secret", "Build key", "agent_api_key", None, None),
        ("secret", "Work login", "site_login", None, None),
        ("secret", "Status checks", "agent_api_key", None, None),
        ("secret", "Test account", "site_login", None, None),
    ];
    let mut list = Checklist::received(
        ID.into(),
        LAPTOP.into(),
        name.into(),
        device_removal::copies::List {
            items: rows
                .into_iter()
                .map(
                    |(domain, name, kind, id, provider)| device_removal::copies::Item {
                        domain: if domain == "credential" {
                            device_removal::copies::Domain::Credential
                        } else {
                            device_removal::copies::Domain::Secret
                        },
                        name: name.into(),
                        kind: kind.into(),
                        id: id.map(str::to_owned),
                        provider: provider.map(str::to_owned),
                        computer: None,
                    },
                )
                .collect(),
            more: false,
        },
    )
    .unwrap();
    list.rows[1].done = true;
    list.rows[3].done = true;
    s.data.device_removal.keys.lists.push(list);
}

pub(super) fn hold(s: &mut App, case: &str, name: &str) {
    let suite: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/desktop-device-removal-v1/desktop-device-removal-v1.json"
    )))
    .unwrap();
    let sample = if case == "removed_connection" {
        "review_single_entry"
    } else {
        case
    };
    let mut reply = suite["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["name"] == sample)
        .unwrap()["reply"]
        .clone();
    if case.starts_with("review") {
        reply["entries"].as_array_mut().unwrap().truncate(4);
        reply["entries"][2]["name"] = json!(format!("Alfonso on {name}"));
        reply["last_approver_warning"] = true.into();
    }
    if case == "removed_connection" {
        reply["state"] = "removed".into();
        reply["removal_id"] = "01ARZ3NDEKTSV4RRFFQ69G5FAV".into();
    }
    if reply.get("expires_at_ms").is_some() {
        reply["expires_at_ms"] = json!(s.model.now + 15 * 60_000);
    }
    let mut flow = Flow::restore(Saved {
        id: ID.into(),
        target_fingerprint: LAPTOP.into(),
        kind: device_removal::Kind::Computer,
        name: name.into(),
        check_id: None,
        ended: false,
    })
    .unwrap();
    flow.connection(Some(1));
    let now = crate::gate::now(s);
    let read = flow.read(true, true, now).unwrap();
    flow.apply(
        read.ticket,
        device_removal::decode(&serde_json::to_vec(&reply).unwrap()),
        now,
        s.model.now,
    );
    s.data.device_removal.flows.insert(LAPTOP.into(), flow);
}

pub(super) fn step(s: &mut App, case: &str, removed: bool, name: &str) {
    page(s, name);
    if removed {
        gone(s);
    } else {
        open_row(s, LAPTOP);
    }
    hold(s, case, name);
    s.open_dialog(
        s.windows.first_id(),
        Dialog::AccountRemoval(Box::new(Opened::new(
            device(name),
            Way::GitHub,
            false,
            None,
        ))),
    );
}
