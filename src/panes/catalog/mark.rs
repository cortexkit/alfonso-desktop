//! The fixed boxes that hold a package logo or its kind's glyph.

use alfonso_core::wire::cloud_catalog::browse::Kind;
use rune::{El, Image, SurfaceFit, el, row};

use crate::palette::Palette;
use crate::source::catalog_reads::Icon;
use crate::state::{App, InWindow};
use crate::ui::icon;
use crate::ui::scale::{PACKAGE_ICON, PACKAGE_LOGO_ICON, RADIUS_PANEL};

use super::kind_icon;

pub(super) const ROW_SIZE: f32 = 24.;

pub(super) enum Mark {
    Row,
    Side,
    ReviewHead(f32),
    ReviewRow,
}

/// Drawing records demand for icons without starting any reads. The
/// virtual list only builds rows in or near its viewport.
pub(super) fn request(s: &InWindow, digest: &str) {
    if !s.data.cloud_catalog.icons.contains_key(digest)
        && s.window()
            .panes
            .catalog
            .icons
            .borrow_mut()
            .insert(digest.to_owned())
    {
        s.wake_for_poll();
    }
}

/// The picture `digest` names, once it is here. Drawn by a row in sight, it
/// asks for a picture that isn't.
pub(in crate::panes) fn picture<'a>(s: &'a InWindow, digest: &str) -> Option<&'a Image> {
    request(s, digest);
    match s.data.cloud_catalog.icons.get(digest) {
        Some(Icon::Ready(image)) => Some(image),
        _ => None,
    }
}

/// The listing may already name a newer release than the one in a review;
/// the image identifies the package, not the reviewed version.
pub(in crate::panes) fn listed_digest<'a>(s: &'a App, name: &str) -> Option<&'a str> {
    s.data
        .cloud_catalog
        .packages
        .iter()
        .flatten()
        .find(|package| package.name == name)
        .and_then(|package| package.icon.as_deref())
}

pub(super) fn draw(s: &InWindow, kind: Kind, digest: Option<&str>, mark: Mark) -> El {
    let p = &s.palette;
    let (size, glyph, radius, ink) = match mark {
        Mark::Row => (ROW_SIZE, 16., 6., p.ink),
        Mark::Side => (32., 18., 8., p.ink),
        Mark::ReviewHead(size) => (size, PACKAGE_LOGO_ICON, RADIUS_PANEL, p.info),
        Mark::ReviewRow => (PACKAGE_ICON, PACKAGE_ICON, 4., p.info),
    };
    let tile = row().size(size, size).shrink_by(0.).a11y_hidden();
    if let Some(image) = digest.and_then(|digest| picture(s, digest)) {
        return logo(p, image, size, radius).test_id("catalog-package-logo");
    }
    let tile = if matches!(mark, Mark::ReviewHead(_)) {
        tile.radius(radius).fill(p.info_wash)
    } else {
        tile
    };
    tile.test_id("catalog-package-glyph")
        .center()
        .child(icon(kind_icon(kind), glyph, ink))
}

/// The logo of the package `name`, once the Catalog's list and the picture are
/// here, in a box of `size`.
pub(in crate::panes) fn package(s: &InWindow, name: &str, size: f32) -> Option<El> {
    let image = picture(s, listed_digest(s, name)?)?;
    Some(logo(&s.palette, image, size, 4.).test_id("package-logo"))
}

/// The logo of the service that the plugin `name` connects, beside the
/// service's name; the mark every plugin has where [`package`] has none.
pub(crate) fn service(s: &InWindow, name: &str, size: f32) -> El {
    package(s, name, size).unwrap_or_else(|| {
        row()
            .size(size, size)
            .shrink_by(0.)
            .center()
            .a11y_hidden()
            .child(icon(kind_icon(Kind::Plugin), size, s.palette.ink_3))
    })
}

/// A package's logo in a box of `size`, on the ground every logo has.
pub(in crate::panes) fn logo(p: &Palette, image: &Image, size: f32, radius: f32) -> El {
    row()
        .size(size, size)
        .shrink_by(0.)
        .a11y_hidden()
        .radius(radius)
        .fill(p.package_logo_ground)
        .border(1., p.rule)
        .border_layout()
        .child(
            el().w_full()
                .h_full()
                .radius(radius - 1.)
                .pixels_fit(image.pixels(), SurfaceFit::Fit),
        )
}
