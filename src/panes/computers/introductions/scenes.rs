//! Pictures of computers that introduce each other, with made-up computers, no
//! input and no calls. Registered in `scene_table.rs`.

use alfonso_core::wire::computers::introductions::{
    Failure, IntroducedBy, LinkReason, LinkState, MissingLink, Pair, WaitingFor,
};
use alfonso_core::wire::computers::{Candidate, Device, DeviceEvent, RemotePairing, Share};
use alfonso_core::wire::pairing::{AlsoPair, Step};

use super::super::{Pick, Storyboard, storyboard, unpair};
use crate::{state::App, views::Component};

const STUDIO: &str = "53478650902321eca613e5b638a18b2e";
const LAPTOP: &str = "563178cd0442e9e27edfc5837991a6b7";
const SERVER: &str = "80b46baa117fd1cda07a7a0f1e07e5a5";
const MINI: &str = "a7f1c0de52b94e6d83a1f0967cbd2e45";
const BOX: &str = "c21e9d7046af4b38b5d2e87f13a60c94";
const LOFT: &str = "e90b5a3c71d84f26a4c7d0b8f6e2913a";
const PHONE: &str = "4a6de0b19c57f382e1d04b7a9f3c5268";
const APP: &str = "c1f2a90b7d3e4856b0a9d8c7e6f51423";
const WINDOW: u64 = 4_294_967_297;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-introduce-code", |s| code(s, true)),
    ("computers-introduce-code-other-side", |s| code(s, false)),
    ("computers-introduce-lines", |s| {
        lines(s, &every_kind(), true)
    }),
    ("computers-introduce-folded", |s| {
        lines(s, &unpaired(4), false)
    }),
    ("computers-introduce-shown", |s| {
        lines(s, &unpaired(4), true)
    }),
    ("computers-introduce-sending", |s| {
        lines(s, &unpaired(3), false);
        s.data.computers.introduction.sending = Some(Pair::new(LAPTOP, SERVER));
    }),
    ("computers-introduce-failed", |s| {
        lines(s, &unpaired(3), false);
        s.data.computers.introduction.failed = Some((
            Pair::new(LAPTOP, SERVER),
            ["laptop".into(), "server".into()],
            Failure::Declined,
        ));
    }),
    ("computers-introduce-row", row),
    ("computers-own-app-counts", own_app_counts),
    ("computers-introduce-unpair", unpairing),
    ("computers-introduce-removed", removed),
    ("computers-introduce-long", |s| long(s, false)),
    ("computers-introduce-narrow", |s| long(s, true)),
];

/// The other computers of the pictures, by pairing id and name.
const COMPUTERS: [(&str, &str); 5] = [
    (LAPTOP, "laptop"),
    (SERVER, "server"),
    (MINI, "mini"),
    (BOX, "build box"),
    (LOFT, "loft"),
];

fn computer(id: &str, name: &str) -> Device {
    Device {
        fingerprint: id.into(),
        name: Some(name.into()),
        platform: Some("macos".into()),
        class: "computer".into(),
        trust: Some("verified".into()),
        tunnel: "established".into(),
        shares: Some(vec![Share {
            module: "claustrum".into(),
            share: "vault".into(),
            label: "Use sign-ins and secrets saved here".into(),
            enabled: true,
            needs_review: false,
        }]),
        remote_pairing: Some(RemotePairing {
            confirm_classes: vec!["phone".into()],
            confirmed_devices: Vec::new(),
            one_app: false,
        }),
        ..Device::default()
    }
}

fn listed(id: &str, name: &str, state: &str) -> Candidate {
    Candidate {
        fingerprint: id.into(),
        name: name.into(),
        platform: "macos".into(),
        state: state.into(),
        online: None,
        last_seen_ms: None,
    }
}

/// This computer, studio, with `devices` paired and `available` in the account
/// besides.
fn stage(
    s: &mut App,
    narrow: bool,
    devices: Vec<Device>,
    links: Vec<MissingLink>,
    available: &[(&str, &str)],
) {
    storyboard(
        s,
        if narrow {
            Storyboard::Narrow
        } else {
            Storyboard::Rest
        },
    );
    if let Some(Ok(list)) = &mut s.data.computers.read {
        let paired = devices.iter().filter(|device| device.class == "computer");
        list.devices = paired
            .map(|device| {
                let name = device.name.as_deref().unwrap_or(&device.fingerprint);
                listed(&device.fingerprint, name, "paired")
            })
            .chain(
                available
                    .iter()
                    .map(|(id, name)| listed(id, name, "available")),
            )
            .collect();
    }
    if let Some(mut inventory) = s.data.computers.inventory.clone() {
        inventory.fingerprint = Some(STUDIO.into());
        inventory.name = Some("studio".into());
        inventory.devices = devices;
        inventory.missing_links = Some(links);
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(inventory));
    }
    // The rules speak of introductions only over a connection that lists them.
    s.data.computers.introduction_epoch = Some(1);
    pick(s).open = None;
}

fn pick(s: &mut App) -> &mut Pick {
    let pane = s
        .shown_panes(crate::state::SCENE)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    let own = &mut s.windows.scene_mut().panes.computers;
    own.panes.entry(pane).or_default()
}

fn open(s: &mut App, id: &str) {
    let pick = pick(s);
    pick.id = Some(id.into());
    pick.open = Some(id.into());
}

fn everyone() -> Vec<Device> {
    COMPUTERS.map(|(id, name)| computer(id, name)).into()
}

fn link(left: &str, right: &str, state: LinkState) -> MissingLink {
    MissingLink {
        left: left.into(),
        right: right.into(),
        state,
        waiting_for: None,
        on: None,
        reason: None,
    }
}

fn unpaired(count: usize) -> Vec<MissingLink> {
    [
        (LAPTOP, SERVER),
        (LAPTOP, MINI),
        (SERVER, MINI),
        (MINI, BOX),
    ]
    .into_iter()
    .take(count)
    .map(|(left, right)| link(left, right, LinkState::NotPaired))
    .collect()
}

/// The row of a computer whose own Alfonso signs for this one, too.
fn own_app_counts(s: &mut App) {
    let mut devices = everyone();
    devices[0].own_app_counts = true;
    if let Some(pairing) = &mut devices[0].remote_pairing {
        pairing.confirm_classes.push("app".into());
    }
    stage(s, false, devices, Vec::new(), &[]);
    open(s, LAPTOP);
}

/// One line of each kind.
fn every_kind() -> Vec<MissingLink> {
    let waiting = |left: &str, right: &str, on: &str, what| MissingLink {
        waiting_for: Some(what),
        on: Some(on.into()),
        ..link(left, right, LinkState::Waiting)
    };
    let refused = |left: &str, right: &str, on: &str, why| MissingLink {
        reason: Some(why),
        on: Some(on.into()),
        ..link(left, right, LinkState::Refused)
    };
    vec![
        link(LAPTOP, SERVER, LinkState::NotPaired),
        waiting(LAPTOP, MINI, MINI, WaitingFor::Connection),
        waiting(LAPTOP, BOX, BOX, WaitingFor::Person),
        waiting(LAPTOP, LOFT, LOFT, WaitingFor::Account),
        waiting(SERVER, MINI, MINI, WaitingFor::Update),
        refused(SERVER, BOX, BOX, LinkReason::Declined),
        refused(SERVER, LOFT, LOFT, LinkReason::NoAnswer),
        refused(MINI, BOX, BOX, LinkReason::MachineAlreadyPaired),
        refused(MINI, LOFT, LOFT, LinkReason::Unknown),
        refused(BOX, LOFT, LOFT, LinkReason::TooMany),
    ]
}

fn lines(s: &mut App, links: &[MissingLink], shown: bool) {
    stage(s, false, everyone(), links.to_vec(), &[]);
    pick(s).pairs_shown = shown;
}

/// The code of a pairing with laptop, on the computer that has the others or
/// on the one that joins them.
fn code(s: &mut App, has_others: bool) {
    let devices = if has_others {
        vec![computer(SERVER, "server"), computer(MINI, "mini")]
    } else {
        Vec::new()
    };
    let others: &[_] = if has_others {
        &[(LAPTOP, "laptop")]
    } else {
        &[(LAPTOP, "laptop"), (SERVER, "server")]
    };
    stage(s, false, devices, Vec::new(), others);
    open(s, LAPTOP);
    let now = s.model.now;
    let pairing = &mut s.data.computer_pairing;
    let generation = pairing.begin(LAPTOP, "laptop");
    pairing.change(generation, |session| {
        session.window = Some(WINDOW);
        session.expires_at = Some(now + 292_000);
        session.step = Step::Code {
            code: "482 913".into(),
            confirm_by: now + 118_000,
            peer_confirmed: false,
            takes_place_of: None,
        };
        session.also_pairs = has_others.then(|| {
            [(SERVER, "server"), (MINI, "mini")]
                .map(|(id, name)| AlsoPair {
                    fingerprint: id.into(),
                    name: Some(name.into()),
                })
                .into()
        });
    });
}

fn through(mut device: Device, id: &str, name: &str) -> Device {
    device.introduced_by = Some(IntroducedBy {
        fingerprint: id.into(),
        name: Some(name.into()),
    });
    device
}

fn row(s: &mut App) {
    let laptop = through(computer(LAPTOP, "laptop"), SERVER, "server");
    let devices = vec![laptop, computer(SERVER, "server")];
    stage(s, false, devices, Vec::new(), &[]);
    open(s, LAPTOP);
}

/// The question about server, which added a phone and an app here, and which
/// laptop was paired through.
fn unpairing(s: &mut App) {
    let mut server = computer(SERVER, "server");
    if let Some(remote) = &mut server.remote_pairing {
        remote.confirmed_devices = vec![PHONE.into(), APP.into()];
    }
    let added = |id: &str, name: &str, class: &str, platform: &str| Device {
        class: class.into(),
        platform: Some(platform.into()),
        shares: None,
        remote_pairing: None,
        ..computer(id, name)
    };
    let devices = vec![
        server,
        through(computer(LAPTOP, "laptop"), SERVER, "server"),
        added(PHONE, "Casey\u{2019}s phone", "phone", "ios"),
        added(APP, "Alfonso on server", "app", "macos"),
    ];
    stage(s, false, devices, Vec::new(), &[]);
    open(s, SERVER);
    pick(s).unpair = Some(unpair::Asking::resting(SERVER));
}

/// The row of server, which left the account. Laptop and mini were paired here
/// through it.
fn removed(s: &mut App) {
    let devices = vec![
        through(computer(LAPTOP, "laptop"), SERVER, "server"),
        through(computer(MINI, "mini"), SERVER, "server"),
    ];
    stage(s, false, devices, Vec::new(), &[]);
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices.push(listed(SERVER, "server", "unavailable"));
    }
    open(s, SERVER);
    pick(s).show_removed = true;
}

/// Long names, two that are the same, a host name and a computer that gave
/// none, with a failure under a long line.
fn long(s: &mut App, narrow: bool) {
    let long =
        "Workstation in the northern communications headquarters interoperability laboratory";
    let mut nameless = computer(LOFT, "");
    nameless.name = None;
    let devices = vec![
        computer(LAPTOP, long),
        computer(SERVER, "server.zone-a.example.internal"),
        computer(MINI, "mini"),
        computer(BOX, "mini"),
        nameless,
    ];
    let mut kept = link(LAPTOP, BOX, LinkState::Refused);
    kept.reason = Some(LinkReason::Declined);
    kept.on = Some(LAPTOP.into());
    let links = vec![
        link(LAPTOP, SERVER, LinkState::NotPaired),
        link(MINI, BOX, LinkState::NotPaired),
        kept,
        link(SERVER, LOFT, LinkState::NotPaired),
    ];
    stage(s, narrow, devices, links, &[]);
    pick(s).pairs_shown = true;
    s.data.computers.introduction.failed = Some((
        Pair::new(LAPTOP, SERVER),
        [long.into(), "server".into()],
        Failure::Refused,
    ));
}
