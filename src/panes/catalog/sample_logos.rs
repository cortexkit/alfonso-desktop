//! Logos for pictures that name a service: each as the Catalog's list holds
//! it, under the full name of the service's plugin. They are drawn here for
//! the pictures; a real one comes from the Catalog.

use alfonso_core::site_icons::body::Format;
use alfonso_core::wire::cloud_catalog::browse;
use serde_json::json;

use crate::shown::Shown;
use crate::source::catalog_reads::Icon;
use crate::state::App;

pub(crate) const GMAIL: &str = "@cortexkit/plugin-google-gmail";
pub(crate) const NOTION: &str = "@cortexkit/plugin-notion";
pub(crate) const LINEAR: &str = "@cortexkit/plugin-linear";
pub(crate) const DRIVE: &str = "@cortexkit/plugin-drive";

const LOGOS: [(&str, &str, &str); 4] = [
    (GMAIL, "d", include_str!("sample-gmail.svg")),
    (NOTION, "e", include_str!("sample-notion.svg")),
    (LINEAR, "f", include_str!("sample-linear.svg")),
    (DRIVE, "c", include_str!("sample-drive.svg")),
];

/// Holds the logos, and their plugins where the Catalog's list lacks them.
/// A picture of the app is set up before its window has started, when no
/// logo can be decoded yet; [`make`] then does it.
pub(crate) fn hold(s: &mut App) {
    hold_set(s, LOGOS);
}

pub(super) fn hold_linear(s: &mut App) {
    hold_set(s, LOGOS.into_iter().filter(|(name, _, _)| *name == LINEAR));
}

fn hold_set(
    s: &mut App,
    logos: impl IntoIterator<Item = (&'static str, &'static str, &'static str)>,
) {
    for (name, digit, svg) in logos {
        let png = crate::source::site_icons::icon_png(Format::Svg, svg.as_bytes())
            .expect("the sample logo draws");
        // Nothing compares a held logo with its digest, so this one is made up.
        let digest = digit.repeat(64);
        let catalog = &mut *s.data.cloud_catalog;
        catalog.sample_logos.push((digest.clone(), png.into()));
        let packages = catalog.packages.get_or_insert_default();
        if let Some(listed) = packages.iter_mut().find(|package| package.name == name) {
            listed.icon = Some(digest);
            continue;
        }
        let page = json!({"schema": "ck-catalog-browse/v1", "packages": [{
            "name": name, "kind": "plugin", "latest_version": "1.0.0",
            "summary": "A plugin.", "first_party": true,
            "published_at": "2026-10-01T09:00:00Z", "icon": {"sha256": digest},
        }]});
        let page = browse::decode(page.to_string().as_bytes()).expect("a sample package");
        packages.extend(page.packages);
    }
    make(s);
}

/// Decodes the logos held, once the window has started.
pub(crate) fn make(s: &mut App) {
    if Shown::peek(&s.data.cloud_catalog).sample_logos.is_empty() || !s.creatures.can_load_picture()
    {
        return;
    }
    let catalog = &mut *s.data.cloud_catalog;
    for (digest, png) in std::mem::take(&mut catalog.sample_logos) {
        if let Some(image) = s.creatures.picture(png) {
            catalog.icons.insert(digest, Icon::Ready(image));
        }
    }
}
