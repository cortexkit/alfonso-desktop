//! Scenes of the Appearance page's Input section: with its keys written as
//! macOS writes them, with Return's menu open, as Windows and Linux write
//! them, and with long words wherever a name goes. The page's own words
//! fit any width; the long scene checks a device's name, which comes from
//! the system and can be any length.

use alfonso_core::input::{KeyChoice, SendKey};
use alfonso_core::panes::settings::Page;

use super::super::{input, sample};
use crate::state::App;

pub(crate) const INPUT_SCENES: &[crate::Scene] = &[
    ("settings-input", |s| show(s, true)),
    ("settings-input-open", |s| {
        show(s, true);
        open(s, |s, pane| input::key_menu(s, pane, SendKey::Return));
    }),
    ("settings-input-other", |s| show(s, false)),
    ("settings-input-long", |s| {
        show(s, true);
        s.pick_send_key(SendKey::Return, KeyChoice::NewLine);
        s.pick_microphone(Some(LONG_DEVICE.into()));
        s.microphones = || {
            vec![
                "MacBook Pro Microphone".into(),
                LONG_DEVICE.into(),
                "External USB Audio Interface With A Name Longer Than Its Row".into(),
            ]
        };
        open(s, input::microphone_menu);
    }),
];

const LONG_DEVICE: &str =
    "Studio Display Microphone (Built-in, Thunderbolt 4) on the Desk by the Window";

/// The Appearance page of the design sample, with the Input section's keys
/// written as macOS writes them (`mac`) or as Windows and Linux do.
fn show(s: &mut App, mac: bool) {
    sample::setup(s, Page::Appearance);
    s.panes.settings.input_mac = mac;
}

/// Opens the menu `menu` makes for the page's Settings pane, as a press on
/// its dropdown would.
fn open(s: &mut App, menu: fn(&App, u64) -> crate::menu::Opened) {
    let window = s.windows.first_id();
    let Some(pane) = s
        .view_of(window)
        .root
        .panes()
        .into_iter()
        .find_map(|(id, part)| (part == crate::views::Component::Settings).then_some(id))
    else {
        return;
    };
    let opened = menu(s, pane);
    *s.windows.get_mut(window).menu = Some(opened);
}
