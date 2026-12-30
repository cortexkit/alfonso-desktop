use alfonso_core::appearance::Theme;

use super::{App, Component, Dialog, Opened, Row};
use crate::panes::computers::{Storyboard, storyboard};

pub(crate) const NAME: &str = "ubuntu-26-04";
pub(crate) const KEY: &str = "example-account-computer";

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-account-only-mixed", |s| {
        show(s, true, false, NAME)
    }),
    ("computers-account-only-alone", |s| {
        show(s, false, false, NAME)
    }),
    ("computers-account-only-dialog", |s| {
        show(s, true, true, NAME)
    }),
    ("computers-account-only-long", |s| {
        show(
            s,
            true,
            true,
            "ubuntu-26-04-at-the-studio-with-the-wide-screen-and-the-new-keyboard",
        )
    }),
];

pub(crate) fn page(s: &mut App, connected: bool) {
    storyboard(s, Storyboard::Rest);
    if !connected && let Some(Ok(list)) = &mut s.data.computers.read {
        list.devices.clear();
    }
    if !connected && let Some(inventory) = &mut s.data.computers.inventory {
        inventory.devices.clear();
    }
}

fn show(s: &mut App, connected: bool, dialog: bool, name: &str) {
    s.pick_theme(Theme::Light);
    page(s, connected);
    let computer = Row {
        key_id: KEY.into(),
        name: name.into(),
    };
    s.panes.computers.account_computers.rows = vec![computer.clone()];
    if dialog {
        let window = s.windows.first_id();
        let pane = s
            .shown_panes(window)
            .into_iter()
            .find(|(_, component)| *component == Component::Computers)
            .unwrap()
            .0;
        s.open_over_page(
            window,
            Dialog::ConnectComputer(Box::new(Opened { pane, computer })),
        );
    }
}
