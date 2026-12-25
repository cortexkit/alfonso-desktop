//! What Alfonso and its Dock plug-in agree on. The app keeps the id of the
//! picked icon color in its own macOS preferences, under [`KEY`], and tells
//! the plug-in of a change. Both draw the color from the same picture, which
//! lies in the plug-in's bundle.

use std::path::{Path, PathBuf};

#[cfg(target_os = "macos")]
mod preference;
#[cfg(target_os = "macos")]
pub use preference::{read, tell};

/// The preference that holds the picked color's id. Automatic is no value.
pub const KEY: &str = "AppIcon";

/// The plug-in's bundle, in the app bundle's `Contents/PlugIns`.
/// `script/bundle.sh` puts it there and names it in the app's Info.plist.
pub const PLUG_IN: &str = "AlfonsoDockTile.docktileplugin";

/// The icon in the color `id`, from the plug-in's bundle at `plug_in`. None
/// for an id without a picture there, so a color that only another version
/// of the app knows shows the app's normal icon.
pub fn picture(plug_in: &Path, id: &str) -> Option<PathBuf> {
    // Only lowercase letters are accepted, so the id never names a path
    // outside the folder.
    if id.is_empty() || !id.bytes().all(|byte| byte.is_ascii_lowercase()) {
        return None;
    }
    let file = plug_in
        .join("Contents/Resources")
        .join(format!("{id}.icns"));
    file.is_file().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every color Settings offers has its picture, and there is no other.
    #[test]
    fn the_pictures_match_colors_json() {
        let icons = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../assets/icon");
        let list: serde_json::Value =
            serde_json::from_slice(&std::fs::read(icons.join("colors/colors.json")).unwrap())
                .unwrap();
        let mut expected: Vec<_> = list["colors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|color| format!("{}.icns", color["id"].as_str().unwrap()))
            .collect();
        expected.sort();
        let mut found: Vec<_> = std::fs::read_dir(icons.join("macos/colors"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".icns"))
            .collect();
        found.sort();
        assert_eq!(found, expected);
    }

    #[test]
    fn only_a_color_with_a_picture_in_the_plug_in_has_one() {
        let folder = tempfile::tempdir().unwrap();
        let resources = folder.path().join("Contents/Resources");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(resources.join("butter.icns"), b"a picture").unwrap();
        std::fs::write(folder.path().join("Contents/outside.icns"), b"a picture").unwrap();
        assert_eq!(
            picture(folder.path(), "butter"),
            Some(resources.join("butter.icns"))
        );
        for id in [
            "",
            "automatic",
            "tangerine",
            "Butter",
            "../outside",
            "./butter",
        ] {
            assert_eq!(picture(folder.path(), id), None, "{id:?}");
        }
    }
}
