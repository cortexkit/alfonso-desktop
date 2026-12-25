use alfonso_core::panes::computers::{self as cards, actions, remote::Adding};
use alfonso_core::wire::remote_pairing::{Candidate, Class, Notice, State};

use super::Access;
use crate::state::App;
use crate::views::Component;

/// Display states for pictures of the Computers pane, with no input or calls.
pub(crate) enum Preview {
    Armed,
    Chooser,
    Code,
    Holding,
    Refused,
    Long,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Storyboard {
    Rest,
    Opened,
    ThisComputer,
    Joined,
    Narrow,
}

/// Example computer names and sharing rows for the list, with no account client.
pub(crate) fn storyboard(s: &mut App, which: Storyboard) {
    use crate::views::{Axis, Child, Extent, Node};
    use alfonso_core::wire::computers::{
        Candidate, Candidates, Device, DeviceEvent, Inventory, Share,
    };

    const REMOTE: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";
    let shares = [
        ("subc", "hub", "Sign up for this computer's hub"),
        ("ckcred", "vault", "Use this computer's vault"),
        (
            "ento",
            "hub_move",
            "Hub move status for your other computers",
        ),
    ];
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![Candidate {
                fingerprint: REMOTE.into(),
                name: "Test VM".into(),
                platform: "macos".into(),
                state: "paired".into(),
                online: None,
                last_seen_ms: None,
            }],
        },
        Vec::new(),
    )));
    s.data
        .computers
        .apply_devices(DeviceEvent::Snapshot(Inventory {
            fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
            name: Some("mac-garden".into()),
            devices: vec![Device {
                fingerprint: REMOTE.into(),
                name: Some("Test VM".into()),
                platform: Some("macos".into()),
                class: "computer".into(),
                trust: None,
                tunnel: "established".into(),
                carrier: Some("relay".into()),
                last_seen: None,
                shares: Some(
                    shares
                        .into_iter()
                        .map(|(module, share, label)| Share {
                            module: module.into(),
                            share: share.into(),
                            label: label.into(),
                            enabled: true,
                            needs_review: false,
                        })
                        .collect(),
                ),
                remote_pairing: None,
                vault_held: None,
                pairing_release_build: None,
                proof: None,
                hub_conflict: None,
                ..Device::default()
            }],
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        }));
    crate::pane_alone(s, Component::Computers);
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    s.panes.computers.storyboard = Some(which);
    let own = &mut s.windows.scene_mut().panes.computers;
    own.panes.entry(pane).or_default().open = match which {
        Storyboard::Opened | Storyboard::Narrow => Some(REMOTE.into()),
        Storyboard::ThisComputer => Some(cards::LOCAL_ROW.into()),
        Storyboard::Rest | Storyboard::Joined => None,
    };
    if which == Storyboard::Narrow {
        let root = s.windows.scene().view.root.clone();
        s.set_shown_root(Node::Split {
            axis: Axis::Row,
            children: vec![Child {
                node: root,
                size: Extent::Px(520. + 2. * crate::shell::PANE_INSET),
            }],
        });
    }
}

pub(crate) fn unpaired_scene(s: &mut App) {
    crate::live_computers_scene(s);
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    let computer = cards::shown(&s.data.computers, false)
        .into_iter()
        .find(|computer| computer.name == "Build box" && computer.state == "available")
        .expect("the recorded unpaired computer");
    let own = &mut s.windows.scene_mut().panes.computers;
    own.panes.entry(pane).or_default().open = Some(computer.fingerprint);
}

pub(crate) fn preview(s: &mut App, which: Preview) {
    crate::live_computers_scene(s);
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find(|(_, which)| *which == Component::Computers)
        .expect("a Computers pane")
        .0;
    let long = matches!(which, Preview::Long);
    if long {
        let state = &mut s.data.computers;
        if let Some(Ok(list)) = &mut state.read {
            list.devices.iter_mut().for_each(|item| {
                item.name = format!(
                    "{} from the northern communications headquarters {}",
                    item.name,
                    "interoperability".repeat(5)
                )
            });
        }
        if let Some(inventory) = &mut state.inventory {
            inventory.name = Some("Workstation with an exceptionally long inventory name and a second equally long descriptive name".into());
            for item in &mut inventory.devices {
                item.name = Some("Pocket terminal with an exceptionally long inventory name and a second equally long descriptive name".into());
                for share in item.shares.iter_mut().flatten() {
                    share.label = "Share the complete long-running interoperability review archive from the other computer".into();
                }
            }
        }
    }
    let shown = cards::shown(&s.data.computers, false);
    let paired = cards::picked(&shown, None).expect("a paired scene computer");
    let candidate = Candidate {
        fingerprint: "e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0e0".into(),
        short_fingerprint: "e0e0e0e0".into(),
        name: if long {
            "Handset for the cross-department interoperability and accessibility laboratory"
        } else {
            "Guest handset"
        }
        .into(),
        platform: "android".into(),
        class: Class::Phone,
    };
    let own = &mut s.windows.scene_mut().panes.computers;
    let pick = own.panes.entry(pane).or_default();
    pick.open = Some(paired.fingerprint.clone());
    if matches!(which, Preview::Armed) {
        pick.armed = Some((paired.fingerprint.clone(), actions::ARMED_FOR.as_secs_f64()));
    }
    let window = s.windows.first_id();
    let pane_state = &mut s.panes.computers;
    match which {
        Preview::Armed => {}
        Preview::Holding => {
            let target = Access::Permission(paired.fingerprint.clone(), Class::Phone);
            pane_state.preview_hold = Some((target.key(), 0.55));
        }
        Preview::Chooser | Preview::Long => {
            pane_state.adding = Some((
                window,
                pane,
                Adding::choose(&paired.fingerprint, &paired.name),
            ));
            s.data.remote_pairing.candidates = Some(vec![candidate, Candidate {
                fingerprint: "abababababababababababababababab".into(),
                short_fingerprint: "abababab".into(),
                name: if long { "Desktop app for infrastructure interoperability testing with an extra descriptive title" } else { "Workshop app" }.into(),
                platform: "linux".into(),
                class: Class::App,
            }]);
            if long {
                s.data.computers.sharing_failed = Some((paired.fingerprint.clone(), "The setting did not reach the receiving computer before the system stopped asking. No change was confirmed. Check the other computer before changing the setting again.".into()));
            }
        }
        Preview::Code | Preview::Refused => {
            let mut adding = Adding::choose(&paired.fingerprint, &paired.name);
            adding.picked(&candidate);
            pane_state.adding = Some((window, pane, adding));
            let id: String = "acacacacacacacacacacacacacacacac".into();
            let coded = matches!(which, Preview::Code);
            pane_state.match_armed = coded.then_some(actions::ARMED_FOR.as_secs_f64());
            s.data.remote_pairing.attempt_id = Some(id.clone());
            s.data.remote_pairing.notice = Some(Notice {
                state: if coded {
                    State::Code {
                        code: "307 584".into(),
                        confirm_by_ms: (s.model.now + 102_000) as u64,
                    }
                } else {
                    State::Failed
                },
                attempt_id: Some(id),
                reason: (!coded).then_some("fed_pairing_busy".into()),
                retry_after_s: (!coded).then_some(1800),
            });
        }
    }
}
