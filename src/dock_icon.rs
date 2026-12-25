//! The picked icon color on the app's real icon, on macOS.
//!
//! While Alfonso runs, the app itself shows it, in the Dock and in the app
//! switcher. While it is closed, the plug-in in the app's bundle
//! (`crates/dock-tile`) shows it, and reads the pick from the app's own
//! preferences. Nothing is written into the bundle and the Finder's own icon
//! for the app stays as it is, because Subconscious, the service the app
//! connects to, checks the bundle's signature at every connection.

use std::path::Path;

use alfonso_core::{appearance::AppIcon, log_line};
use alfonso_dock_tile_pick as pick;

/// Shows `icon` now, and keeps it for the plug-in. Only for the person's own
/// live window. Without a bundle, as under `cargo run`, there is neither a
/// plug-in nor a picture, and nothing to do.
pub(crate) fn show(icon: AppIcon) {
    let Some(app) = alfonso_core::instance::bundle_id() else {
        return;
    };
    let plug_in = alfonso_own_files::installed("PlugIns", pick::PLUG_IN);
    let running = plug_in.map_or(rune::AppIcon::Bundle, |plug_in| running(&plug_in, icon));
    if let Err(error) = rune::set_app_icon_choice(running) {
        log_line!("app icon: couldn't show {}: {error}", icon.word());
    }
    if !pick::tell(&app, id(icon)) {
        log_line!("app icon: couldn't keep {} for the Dock", icon.word());
    }
}

/// What the plug-in is told: the color's id, and nothing for Automatic.
fn id(icon: AppIcon) -> Option<&'static str> {
    (icon != AppIcon::Automatic).then(|| icon.word())
}

/// The icon the running app shows: the picture in the plug-in's bundle, so
/// that both show the same one. For Automatic the bundle's own icon, which
/// macOS draws light, dark, tinted or clear as the person chose.
fn running(plug_in: &Path, icon: AppIcon) -> rune::AppIcon {
    let Some(id) = id(icon) else {
        return rune::AppIcon::Bundle;
    };
    let picture = pick::picture(plug_in, id).and_then(|file| std::fs::read(file).ok());
    if picture.is_none() {
        log_line!("app icon: no picture of {id} in {}", plug_in.display());
    }
    picture.map_or(rune::AppIcon::Bundle, rune::AppIcon::Image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_color_shows_its_picture_and_automatic_the_bundles_own_icon() {
        let folder = std::env::temp_dir().join(format!("alfonso-dock-icon-{}", std::process::id()));
        let resources = folder.join("Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        for icon in AppIcon::ALL {
            std::fs::write(resources.join(format!("{}.icns", icon.word())), icon.word()).unwrap();
        }
        for icon in AppIcon::ALL {
            let expected = match icon {
                AppIcon::Automatic => rune::AppIcon::Bundle,
                color => rune::AppIcon::Image(color.word().into()),
            };
            assert_eq!(running(&folder, icon), expected);
        }
        std::fs::remove_file(resources.join("plum.icns")).unwrap();
        assert_eq!(running(&folder, AppIcon::Plum), rune::AppIcon::Bundle);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
