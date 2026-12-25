//! Scenes of the Appearance page's App icon row, which only the Settings on
//! macOS show yet: with Automatic picked, with a light and a dark color picked,
//! and with the keyboard on a tile that isn't picked.

use alfonso_core::appearance::AppIcon;
use alfonso_core::panes::settings::Page;

use super::super::sample;
use crate::state::App;

pub(crate) const APP_ICON_SCENES: &[crate::Scene] = &[
    ("settings-app-icon", |s| show(s, AppIcon::Automatic)),
    ("settings-app-icon-butter", |s| show(s, AppIcon::Butter)),
    ("settings-app-icon-black", |s| show(s, AppIcon::Black)),
    ("settings-app-icon-keys", |s| {
        show(s, AppIcon::Butter);
        s.panes.settings.scene_focus = Some(AppIcon::Mint.word().into());
    }),
];

/// The Appearance page of the design sample with the row, and `icon` picked.
fn show(s: &mut App, icon: AppIcon) {
    sample::setup(s, Page::Appearance);
    s.panes.settings.icon_offered = true;
    s.pick_icon(icon);
}
