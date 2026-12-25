//! Pictures of renaming this computer at each step, with no input and no
//! calls: the sample computers with office-linux beside Test VM, and this
//! computer's row open. Registered in `scene_table.rs`.

use alfonso_core::wire::computer_name::Refusal;
use alfonso_core::wire::computers::{Candidate, Device};

use super::super::{Storyboard, storyboard};
use crate::{state::App, views::Component};

enum Step {
    Rest,
    Edit,
    Long,
    Saving,
    Refused(Refusal),
    Done,
    /// Done, with the longest name Callosum holds in the row's heading line
    /// (beside "This computer"), beside "Name" and over the line under it.
    LongName,
}

/// The steps of renaming, registered in `scene_table.rs`.
pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-rename-rest", |s| show(s, Step::Rest)),
    ("computers-rename-edit", |s| show(s, Step::Edit)),
    ("computers-rename-long", |s| show(s, Step::Long)),
    ("computers-rename-saving", |s| show(s, Step::Saving)),
    ("computers-rename-refused", |s| {
        show(s, Step::Refused(Refusal::CloudRefused))
    }),
    ("computers-rename-signin", |s| {
        show(s, Step::Refused(Refusal::NotSignedIn))
    }),
    ("computers-rename-unavailable", |s| {
        show(s, Step::Refused(Refusal::Unavailable))
    }),
    ("computers-rename-done", |s| show(s, Step::Done)),
    ("computers-rename-long-name", |s| show(s, Step::LongName)),
];

/// The name typed in the pictures.
const NEW_NAME: &str = "Studio desk";
/// 66 bytes, over the 64 Callosum takes.
const TOO_LONG: &str = "The big studio desk by the window, with the second screen and lamp";
/// 64 bytes, the most Callosum takes.
const LONGEST: &str = "Studio desk by the north window, with the second screen and lamp";

const LINUX: &str = "5e6f7a8b9c0d1e2f3a4b5c6d7e8f9a0b";

fn show(s: &mut App, step: Step) {
    storyboard(s, Storyboard::ThisComputer);
    if let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices.push(Candidate {
            fingerprint: LINUX.into(),
            name: "office-linux".into(),
            platform: "linux".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        });
    }
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.devices.push(Device {
            fingerprint: LINUX.into(),
            name: Some("office-linux".into()),
            platform: Some("linux".into()),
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
        });
    }
    let window = s.windows.first_id();
    let pane = s
        .shown_panes(window)
        .into_iter()
        .find(|(_, component)| *component == Component::Computers)
        .expect("a Computers pane")
        .0;
    let held = &mut s.data.computers;
    match step {
        Step::Rest => {}
        Step::Edit => super::show_for_scene(s, window, pane, NEW_NAME, true),
        Step::Long => super::show_for_scene(s, window, pane, TOO_LONG, true),
        Step::Saving => {
            held.rename.begin(NEW_NAME);
            // The field takes no typing while the name is on its way, so
            // the picture shows no caret in it.
            super::show_for_scene(s, window, pane, NEW_NAME, false);
        }
        Step::Refused(refusal) => {
            held.rename.begin(NEW_NAME);
            held.apply_rename(Err(refusal));
            super::show_for_scene(s, window, pane, NEW_NAME, true);
        }
        Step::Done => {
            held.rename.begin(NEW_NAME);
            held.apply_rename(Ok(Some(NEW_NAME.into())));
        }
        Step::LongName => {
            held.rename.begin(LONGEST);
            held.apply_rename(Ok(Some(LONGEST.into())));
        }
    }
}
