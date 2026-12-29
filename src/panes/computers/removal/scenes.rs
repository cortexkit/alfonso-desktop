//! Pictures of removing a computer or a phone from the account: the rows'
//! button, the question, each step after it, the keys to change and the way
//! back to them. The names and the words to compare are made up, and the
//! windows only look: no press in them does anything.

use alfonso_core::account_login::Secret;
use alfonso_core::wire::computers::introductions::IntroducedBy;
use alfonso_core::wire::computers::{
    Candidate, Device as Paired, DeviceEvent, RemotePairing, Share,
};
use alfonso_core::wire::device_approvals::{Card, Kind as CardKind};

use super::super::{Storyboard, storyboard};
use super::*;
use crate::state::SCENE;

const LAPTOP: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
const OFFICE: &str = "9d4177b0e2c51a0844f6b3d9c07e5a12";
const PHONE: &str = "80b46baa117fd1cda07a7a0f1e07e5a5";
const REQUEST: &str = "removal-7f3a";
const MINUTE: i64 = 60_000;
const TAIL: &str =
    " in the northern communications headquarters interoperability laboratory, second floor";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("remove-computer-row", |s| {
        page(s, "");
        open_row(s, LAPTOP);
    }),
    ("remove-computer-question", |s| ask(s, LAPTOP, "")),
    ("remove-computer-main-question", |s| {
        ask(s, LAPTOP, "");
        is_main(s, LAPTOP);
    }),
    ("remove-computer-sign-in", |s| {
        let until_ms = s.model.now + 15 * MINUTE;
        let phrase = Secret::new("K7QF-2MXD-R9TW");
        step(s, State::SignIn { phrase, until_ms });
    }),
    ("remove-computer-approval", |s| {
        let removes_at_ms = Some(s.model.now + 48 * 60 * MINUTE);
        step(s, State::Approval { removes_at_ms });
        s.data.device_approvals.read = Some(Ok(vec![request_card(s.model.now)].into()));
    }),
    ("remove-computer-removed", |s| removed(s, "", keys(""))),
    ("remove-computer-still-paired", |s| {
        removed(s, "", keys(""));
        came_through_laptop(s);
    }),
    ("remove-computer-half", |s| {
        page(s, "");
        gone(s);
        show(
            s,
            State::Removed {
                both_gone: false,
                delivered: true,
            },
            Keys::Reading,
            "",
        );
    }),
    ("remove-computer-unpaired-row", |s| {
        page(s, "");
        unpaired(s);
        open_row(s, LAPTOP);
    }),
    ("remove-computer-refused", |s| {
        step(s, State::Refused(rules::Reason::Expired));
    }),
    ("remove-computer-phone", |s| ask(s, PHONE, "")),
    ("remove-computer-phone-row", |s| {
        page(s, "");
        open_row(s, PHONE);
    }),
    ("remove-computer-on-way-row", |s| {
        page(s, "");
        open_row(s, LAPTOP);
        let removes_at_ms = Some(s.model.now + 48 * 60 * MINUTE);
        hold(s, State::Approval { removes_at_ms }, Keys::Reading, "");
    }),
    ("remove-computer-from-unpair", |s| {
        page(s, "");
        open_row(s, LAPTOP);
        let pane = computers_pane(s);
        let own = &mut s.windows.scene_mut().panes.computers;
        own.panes.entry(pane).or_default().unpair = Some(unpair::Asking::resting(LAPTOP));
    }),
    ("remove-computer-question-long", |s| ask(s, LAPTOP, TAIL)),
    ("remove-computer-removed-long", |s| {
        let Keys::Rows(mut rows) = keys(TAIL) else {
            unreachable!("the scene's keys are listed")
        };
        rows.extend(rows.clone());
        removed(s, TAIL, Keys::Rows(rows));
    }),
    ("remove-computer-keys-to-change", |s| {
        crate::panes::sign_ins::scenes::rest(s);
        let Keys::Rows(mut rows) = keys("") else {
            unreachable!("the scene's keys are listed")
        };
        rows.extend(rows.clone());
        hold(s, REMOVED, Keys::Rows(rows), "");
    }),
];

const REMOVED: State = State::Removed {
    both_gone: true,
    delivered: true,
};

fn paired(id: &str, name: String, class: &str, platform: &str) -> Paired {
    Paired {
        fingerprint: id.into(),
        name: Some(name),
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
        introduced_by: None,
        app_version: None,
        batch_left_out: None,
    }
}

fn laptop(tail: &str) -> String {
    format!("Anna\u{2019}s laptop{tail}")
}

fn phone(tail: &str) -> String {
    format!("Ada\u{2019}s phone{tail}")
}

/// Computers with Anna's laptop, which added Ada's phone here, and Office.
/// `tail` makes the names long.
fn page(s: &mut App, tail: &str) {
    storyboard(s, Storyboard::Joined);
    s.windows.scene_mut().gate.look_only();
    let row = |id: &str, name: String, platform: &str| Candidate {
        fingerprint: id.into(),
        name,
        platform: platform.into(),
        state: "paired".into(),
        online: None,
        last_seen_ms: None,
    };
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices = vec![
            row(LAPTOP, laptop(tail), "macos"),
            row(OFFICE, "Office".into(), "linux"),
        ];
    }
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory.name = Some("Studio".into());
        let mut computer = paired(LAPTOP, laptop(tail), "computer", "macos");
        computer.shares = Some(vec![Share {
            module: "claustrum".into(),
            share: "vault".into(),
            label: "Use sign-ins and secrets saved here".into(),
            enabled: true,
            needs_review: false,
        }]);
        computer.remote_pairing = Some(RemotePairing {
            confirm_classes: vec!["phone".into()],
            confirmed_devices: vec![PHONE.into()],
        });
        inventory.devices = vec![
            computer,
            paired(OFFICE, "Office".into(), "computer", "linux"),
            paired(PHONE, phone(tail), "phone", "ios"),
        ];
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
}

/// `id` is the person's main computer.
fn is_main(s: &mut App, id: &str) {
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory.hub = Some(id.into());
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
}

fn computers_pane(s: &App) -> u64 {
    s.shown_panes(SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0
}

fn open_row(s: &mut App, id: &str) {
    let pane = computers_pane(s);
    let own = &mut s.windows.scene_mut().panes.computers;
    let pick = own.panes.entry(pane).or_default();
    pick.id = Some(id.into());
    pick.open = Some(id.into());
}

/// The laptop is in the account, and not paired with this computer.
fn unpaired(s: &mut App) {
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices[0].state = "available".into();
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

/// The account has removed the laptop, so its row is gone.
fn gone(s: &mut App) {
    unpaired(s);
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices.remove(0);
    }
}

/// Office was paired here through the laptop that is gone.
fn came_through_laptop(s: &mut App) {
    let held = &mut s.data.computers;
    held.introduction_epoch = Some(1);
    let Some(mut inventory) = held.inventory.clone() else {
        return;
    };
    for device in &mut inventory.devices {
        if device.fingerprint == OFFICE {
            device.trust = Some("verified".into());
            device.introduced_by = Some(IntroducedBy {
                fingerprint: LAPTOP.into(),
                name: None,
            });
        }
    }
    held.apply_devices(DeviceEvent::Snapshot(inventory));
}

fn device(tail: &str) -> Device {
    Device {
        fingerprint: LAPTOP.into(),
        name: laptop(tail),
        kind: Kind::Computer,
        fonsos: vec!["Cedar".into(), "Mae".into()],
    }
}

fn ask(s: &mut App, id: &str, tail: &str) {
    page(s, tail);
    open_row(s, id);
    let device = if id == PHONE {
        rules::device(&s.data.computers, id).expect("the scene's phone is paired")
    } else {
        device(tail)
    };
    let window = s.windows.first_id();
    s.open_dialog(
        window,
        Dialog::AccountRemoval(Box::new(Opened::asking(device, Way::GitHub))),
    );
}

/// Has the app follow the laptop's removal, with no dialog.
fn hold(s: &mut App, state: State, keys: Keys, tail: &str) {
    let now = s.fleet_model().now;
    let mut removal = Removal::asked(device(tail), Way::GitHub);
    removal.id = Some(REQUEST.into());
    removal.state = state;
    removal.keys = keys;
    removal.removed_at_ms = Some(now);
    follow(s, removal);
}

fn show(s: &mut App, state: State, keys: Keys, tail: &str) {
    hold(s, state, keys, tail);
    let removal = followed(s, LAPTOP).expect("the scene's removal is held");
    let opened = Opened::following(removal);
    let window = s.windows.first_id();
    s.open_dialog(window, Dialog::AccountRemoval(Box::new(opened)));
}

/// The dialog at `state`, over the open row of the laptop.
fn step(s: &mut App, state: State) {
    page(s, "");
    open_row(s, LAPTOP);
    show(s, state, Keys::Reading, "");
}

fn removed(s: &mut App, tail: &str, keys: Keys) {
    page(s, tail);
    gone(s);
    show(s, REMOVED, keys, tail);
}

/// Three keys to change and one that was changed.
fn keys(tail: &str) -> Keys {
    let row = |id: &str, name: &str, provider: Option<(&str, &str)>, action: &str| KeyRow {
        id: id.into(),
        name: format!("{name}{tail}"),
        provider: provider.map(|(id, name)| rules::Provider {
            id: id.into(),
            name: name.into(),
        }),
        action: rules::KeyAction::named(action),
        done: false,
    };
    Keys::Rows(vec![
        row(
            "apikey:anthropic",
            "Anthropic API key",
            Some(("anthropic", "Anthropic")),
            "change_key",
        ),
        KeyRow {
            done: true,
            ..row(
                "apikey:openai",
                "OpenAI API key",
                Some(("openai", "OpenAI")),
                "change_key",
            )
        },
        row(
            "oauth:github",
            "GitHub",
            Some(("github", "GitHub")),
            "sign_in_again",
        ),
        row(
            "bot:cedar",
            "Cedar\u{2019}s GitHub bot",
            Some(("github", "GitHub")),
            "make_new_key",
        ),
    ])
}

/// The account's request that the laptop's removal waits on.
fn request_card(now: i64) -> Card {
    Card {
        kind: CardKind::Removal,
        id: REQUEST.into(),
        revision: Some("1".into()),
        device_name: laptop(""),
        platform: "macos".into(),
        fingerprint: LAPTOP.into(),
        code: Some("482916037554".into()),
        created_at: Some(now),
        due_at: Some(now + 48 * 60 * MINUTE),
        hold: None,
        replaces: false,
        computer_pair: false,
    }
}
