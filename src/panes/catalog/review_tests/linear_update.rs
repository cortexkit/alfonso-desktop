//! The update review of CortexKit's Linear plugin from 1.0.0 to 1.0.1 (the
//! `catalog-plugin-update-linear` scene), at both reference window sizes:
//! its heading names the publisher and both versions on one line, whose
//! spoken label adds the exact package, and nothing under it says them again; the one server address
//! its plugin needs, already signed in, says so on the card's Address row
//! in place of the section to connect it.

use std::time::{Duration, Instant};

use rune::{ElementInfo, Runtime};

use super::super::review::META;
use super::super::review_scenes::linear_update::{FROM, LONG_FROM, LONG_PACKAGE, TO};
use crate::screen_tests::buttons::scene;
use crate::state::App;

const PACKAGE: &str = "@cortexkit/plugin-linear";
const ADDRESS: &str = "https://mcp.linear.app/mcp";
const SIZES: [(f32, f32); 2] = [(1280., 800.), (980., 640.)];

/// The live elements drawn inside the dialog.
fn dialog(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements()
        .into_iter()
        .filter(|e| !e.exiting && e.path.contains("/dialog-surface/"))
        .collect()
}

/// The scene `name` at `size`, once its card's Address row says it is
/// connected: the rows' answer can take a few frames to show.
fn connected(name: &str, size: (f32, f32)) -> Runtime<App> {
    let mut rt = scene(name, size);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !dialog(&rt)
        .iter()
        .any(|e| e.text.as_deref() == Some(alfonso_core::connect::CONNECTED))
    {
        assert!(
            Instant::now() < deadline,
            "{size:?}: Connected was never drawn"
        );
        rt.frame(0.01);
        std::thread::sleep(Duration::from_millis(5));
    }
    rt
}

fn texts(elements: &[ElementInfo], words: &str) -> Vec<ElementInfo> {
    elements
        .iter()
        .filter(|e| e.text.as_deref() == Some(words))
        .cloned()
        .collect()
}

#[test]
fn the_heading_says_the_publisher_package_and_both_versions_once() {
    for size in SIZES {
        let rt = connected("catalog-plugin-update-linear", size);
        let shown = dialog(&rt);
        assert!(
            !shown.iter().any(|e| e
                .text
                .as_deref()
                .is_some_and(|text| text.starts_with("Updates version"))),
            "{size:?}: the old version is said again under the heading"
        );
        assert!(
            !shown.iter().any(|e| e
                .text
                .as_deref()
                .is_some_and(|text| text.starts_with("Publisher:"))),
            "{size:?}: the card names the publisher the heading names"
        );
        // One line under the title, in its order: the publisher, then both
        // versions. The exact package is only spoken there.
        let line = shown
            .iter()
            .find(|e| e.key.as_deref() == Some(META))
            .unwrap_or_else(|| panic!("{size:?}: no line under the title"));
        let said: Vec<&str> = shown
            .iter()
            .filter(|e| e.path.starts_with(&format!("{}/", line.path)))
            .filter_map(|e| e.text.as_deref())
            .filter(|text| *text != "\u{b7}")
            .collect();
        let versions = format!("{FROM} \u{2192} {TO}");
        assert_eq!(said, ["CortexKit", versions.as_str()], "{size:?}");
        assert_eq!(
            line.label.as_deref(),
            Some(format!("CortexKit, {PACKAGE}, {versions}").as_str()),
            "{size:?}"
        );
        assert!(texts(&shown, PACKAGE).is_empty(), "{size:?}");
        for words in ["CortexKit", "Linear"] {
            assert_eq!(
                texts(&shown, words).len(),
                1,
                "{size:?}: {words} said twice"
            );
        }
        // The section's own caption and the module's are left out.
        for caption in ["PLUGINS (SERVICE CONNECTIONS)", "CHOOSE WHAT IT MAY USE"] {
            assert!(texts(&shown, caption).is_empty(), "{size:?}: {caption}");
        }
    }
}

#[test]
fn a_connected_address_says_so_on_the_cards_address_row() {
    for size in SIZES {
        let rt = connected("catalog-plugin-update-linear", size);
        let shown = dialog(&rt);
        assert!(
            !shown
                .iter()
                .any(|e| e.key.as_deref() == Some("connect-section")),
            "{size:?}: the section to connect stands though nothing is left to connect"
        );
        assert!(texts(&shown, alfonso_core::connect::NOTE).is_empty());
        let [address] = &texts(&shown, ADDRESS)[..] else {
            panic!("{size:?}: the address isn't shown on one row");
        };
        let [mark] = &texts(&shown, alfonso_core::connect::CONNECTED)[..] else {
            panic!("{size:?}: Connected isn't shown once");
        };
        // At the end of the Address row: after the address, on its line.
        let middle = |e: &ElementInfo| e.rect[1] + e.rect[3] / 2.;
        assert!(
            mark.rect[0] >= address.rect[0] + address.rect[2] - 0.5
                && (middle(mark) - middle(address)).abs() <= address.rect[3] / 2.,
            "{size:?}: Connected {:?} isn't at the end of the Address row {:?}",
            mark.rect,
            address.rect
        );
    }
}

/// A package's exact name, however long, takes no room under the title: the
/// line keeps the publisher and the versions, and says the name aloud.
#[test]
fn a_long_package_name_is_spoken_but_takes_no_room_under_the_title() {
    for size in SIZES {
        let rt = connected("catalog-plugin-update-linear-long", size);
        let shown = dialog(&rt);
        let line = shown
            .iter()
            .find(|e| e.key.as_deref() == Some(META))
            .unwrap_or_else(|| panic!("{size:?}: no line under the title"));
        assert!(texts(&shown, LONG_PACKAGE).is_empty(), "{size:?}");
        let versions = format!("{LONG_FROM} \u{2192} {TO}");
        assert_eq!(
            line.label.as_deref(),
            Some(format!("CortexKit, {LONG_PACKAGE}, {versions}").as_str()),
            "{size:?}"
        );
        let publisher = &texts(&shown, "CortexKit")[0];
        assert!(
            line.rect[3] <= publisher.rect[3] + 0.5,
            "{size:?}: the line takes more than one: {:?}",
            line.rect
        );
    }
}
