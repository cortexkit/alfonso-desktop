//! Pictures of the one-step pairing card at each step, with example
//! computers and no batch, call or account library behind them.

use alfonso_core::panes::computers::one_step::{Action, Again};
use alfonso_core::panes::computers::one_step::{Computer, Standing, Step};
use alfonso_core::wire::computers::{Candidate, Device};

use super::{Owner, Story};
use crate::panes::computers::device_access::scenes::{PHONE, Story as AccessStory, stage};
use crate::state::App;

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-phone-all-rest", |s| phone(s, None)),
    ("computers-phone-all-confirming", |s| {
        phone(
            s,
            Some((Step::Confirming, [Standing::Waiting, Standing::Waiting])),
        )
    }),
    ("computers-phone-all-accept", |s| {
        phone(
            s,
            Some((Step::Accepting, [Standing::Waiting, Standing::Waiting])),
        )
    }),
    ("computers-phone-all-pairing", |s| {
        phone(
            s,
            Some((Step::Pairing, [Standing::Paired, Standing::Pairing])),
        )
    }),
    ("computers-phone-all-some", |s| {
        phone(
            s,
            Some((Step::Ended, [Standing::Paired, Standing::NotAllowed])),
        )
    }),
    ("computers-phone-all-done", |s| {
        phone(s, Some((Step::Ended, [Standing::Paired, Standing::Paired])))
    }),
    ("computers-phone-all-left-out", |s| {
        phone(s, None);
        leave_out(s);
    }),
    ("computers-phone-all-left-out-confirming", |s| {
        phone(
            s,
            Some((Step::Confirming, [Standing::Waiting, Standing::Waiting])),
        );
        leave_out(s);
    }),
    ("computers-all-rest", |s| this_app(s, Mine::Rest)),
    ("computers-all-confirming", |s| {
        this_app(s, Mine::Confirming)
    }),
    ("computers-all-pairing", |s| this_app(s, Mine::Pairing)),
    ("computers-all-done", |s| this_app(s, Mine::Done)),
    ("computers-all-some", |s| this_app(s, Mine::Some)),
    ("computers-all-alarm", |s| this_app(s, Mine::Alarm)),
    ("computers-all-declined", |s| this_app(s, Mine::Declined)),
    ("computers-all-narrow", |s| this_app(s, Mine::Narrow)),
    ("computers-all-long", |s| this_app(s, Mine::Long)),
];

/// The example computers, by fingerprint, name and system.
const COMPUTERS: [(&str, &str, &str); 3] = [
    ("1a2b3c4d5e6f708192a3b4c5d6e7f801", "Test VM", "macos"),
    ("5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b", "office-linux", "linux"),
    ("9c0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f", "studio-pc", "windows"),
];

fn computer(fingerprint: &str, name: &str, platform: &str) -> Device {
    Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: Some(platform.into()),
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: Some("direct".into()),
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

/// This computer's computers in the list and the inventory: the first
/// `count` examples, in place of the ones the base scene has.
fn computers(s: &mut App, count: usize) {
    let shown = &COMPUTERS[..count];
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices = shown
            .iter()
            .map(|(fingerprint, name, platform)| Candidate {
                fingerprint: (*fingerprint).into(),
                name: (*name).into(),
                platform: (*platform).into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            })
            .collect();
    }
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory
            .devices
            .retain(|d| d.class != "computer" && d.class != "app");
        inventory.devices.splice(
            0..0,
            shown
                .iter()
                .map(|(fingerprint, name, platform)| computer(fingerprint, name, platform)),
        );
    }
}

fn example(index: usize, standing: Standing) -> Computer {
    let (fingerprint, name, _) = COMPUTERS[index];
    Computer {
        name: Some(name.into()),
        short_fp: fingerprint[..8].into(),
        standing,
    }
}

/// The phone's row opened, at rest with what the phone may use here, or at
/// a step of its card.
fn phone(s: &mut App, step: Option<(Step, [Standing; 2])>) {
    stage(s, AccessStory::Opened);
    computers(s, 2);
    let held = &mut s.panes.computers;
    held.storyboard = None;
    held.one_step.offered.devices = true;
    held.one_step.story = step.map(|(step, [first, second])| Story {
        owner: Owner::Device(PHONE.into()),
        step,
        computers: vec![example(0, first), example(1, second)],
    });
}

/// A third computer, connected, whose version can't take part.
fn leave_out(s: &mut App) {
    computers(s, 3);
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.devices[2].batch_left_out = Some("older_version".into());
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mine {
    Rest,
    Confirming,
    Pairing,
    Done,
    Some,
    Alarm,
    Declined,
    Narrow,
    Long,
}

/// This app's card under the computer list, with the account joined.
fn this_app(s: &mut App, mine: Mine) {
    use crate::views::{Axis, Child, Extent, Node};
    crate::panes::computers::storyboard(s, crate::panes::computers::Storyboard::Rest);
    computers(s, 3);
    crate::panes::computers::desktop::scenes::joined(s);
    let held = &mut s.panes.computers;
    held.storyboard = None;
    held.one_step.offered.this_app = true;
    let lost = Standing::NoAnswer {
        check: Some(Action::Check("example".into())),
    };
    let (step, standings, linked) = match mine {
        Mine::Rest => (
            Step::Rest {
                others: 3,
                name: None,
            },
            None,
            0,
        ),
        Mine::Declined => (Step::Again(Again::NotConfirmed), None, 0),
        Mine::Confirming => (
            Step::Confirming,
            Some([Standing::Waiting, Standing::Waiting, Standing::Waiting]),
            0,
        ),
        Mine::Pairing => (
            Step::Pairing,
            Some([Standing::Paired, Standing::Pairing, Standing::Waiting]),
            0,
        ),
        Mine::Done => (
            Step::Ended,
            Some([Standing::Paired, Standing::Paired, Standing::Paired]),
            3,
        ),
        Mine::Some | Mine::Narrow | Mine::Long => (
            Step::Ended,
            Some([Standing::Paired, Standing::NotAllowed, lost]),
            1,
        ),
        Mine::Alarm => (
            Step::Ended,
            Some([
                Standing::Paired,
                Standing::Intercepted,
                Standing::LeftOut {
                    offered: Some("studio-pc".into()),
                },
            ]),
            1,
        ),
    };
    let mut examples: Vec<Computer> = standings
        .map(|standings| {
            standings
                .into_iter()
                .enumerate()
                .map(|(i, standing)| example(i, standing))
                .collect()
        })
        .unwrap_or_default();
    // The left-out computer is named only by mac-garden, so the card names
    // it as unknown.
    if mine == Mine::Alarm {
        examples[2].name = None;
    }
    if mine == Mine::Long {
        for example in &mut examples {
            if let Some(name) = &mut example.name {
                *name = format!("{name} in the cross-department interoperability laboratory");
            }
        }
        if let Some(Ok(list)) = &mut s.data.computers.read {
            for item in &mut list.devices {
                item.name = format!(
                    "{} in the cross-department interoperability laboratory",
                    item.name
                );
            }
        }
    }
    let held = &mut s.panes.computers;
    for (fingerprint, ..) in &COMPUTERS[..linked] {
        held.linked.insert((*fingerprint).into());
    }
    held.one_step.story = Some(Story {
        owner: Owner::ThisApp,
        step,
        computers: examples,
    });
    if mine == Mine::Narrow {
        let root = s.view_of(crate::state::SCENE).root.clone();
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: vec![Child {
                node: root,
                size: Extent::Px(520. + 2. * crate::shell::PANE_INSET),
            }],
        });
    }
}
