//! The Appearance page's App icon row: a tile for each color that can stand
//! behind Alfonso in the app's icon, Automatic first.

use std::sync::OnceLock;

use alfonso_core::appearance::AppIcon;
use alfonso_core::panes::settings::{self as rules, app_icon as words};
use rune::{Cursor, El, Key, KeyEvent, Mods, Pixels, Spring, Tx, col, el, row};

use super::line;
use crate::state::{App, InWindow};
use crate::ui::scale::{RADIUS_CARD, S2, S8, S12, SETTINGS_ROW_MIN};
use crate::ui::{MEDIUM, REGULAR};

/// A tile's side.
const TILE: f32 = 44.;
/// The room between two tiles, across and down.
const GAP: f32 = S8;
/// The room between the picked tile's ring and its picture, which is that
/// much smaller, its corners following the ring's.
const RING_ROOM: f32 = S2;
const PICKED_PICTURE: f32 = TILE - 2. * (RING_ROOM + 1.);
const PICKED_RADIUS: f32 = RADIUS_CARD - RING_ROOM - 1.;
/// The title's type size and that of the quieter words, as on the page's
/// other rows.
const TITLE_SIZE: f32 = 14.;
const WORDS_SIZE: f32 = 12.;

/// The icon picked, where Settings shows the row.
pub(super) fn offered(s: &App) -> Option<AppIcon> {
    let icon = s.appearance.icon.pick();
    s.panes.settings.icon_offered.then_some(icon)
}

pub(super) fn group_key(pane: u64) -> String {
    format!("app-icon-choices-{pane}")
}

pub(super) fn tile_key(pane: u64, icon: AppIcon) -> String {
    format!("app-icon-{pane}-{}", icon.word())
}

/// The row: its name and, at the right, the pick's; what it does; and the
/// tiles over its whole width.
pub(super) fn card(s: &InWindow, pane: u64) -> El {
    let p = &s.palette;
    let picked = s.appearance.icon.pick();
    let (across, down) = super::row_room(pane);
    let title = row()
        .w_full()
        .min_w(0.)
        .gap(S12)
        .center_y()
        .child(
            line(words::LABEL, TITLE_SIZE, MEDIUM, p.ink)
                .min_w(0.)
                .shrink()
                .grow(1.),
        )
        .child(
            line(words::name(picked), WORDS_SIZE, REGULAR, p.ink_3)
                .key("app-icon-picked")
                .nowrap(),
        );
    col()
        .key("settings-app-icon")
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .gap(S12)
        .motion(Spring::NONE)
        .px(across)
        .py(down)
        .fill(p.sheet)
        .child(
            col().w_full().min_w(0.).child(title).child(
                line(words::DESCRIPTION, WORDS_SIZE, REGULAR, p.ink_3)
                    .min_w(0.)
                    .wrap_anywhere(),
            ),
        )
        .child(tiles(s, pane, picked))
}

fn tiles(s: &InWindow, pane: u64, picked: AppIcon) -> El {
    row()
        .key(group_key(pane))
        .role("radiogroup")
        .label_static(words::LABEL)
        .description_static(words::DESCRIPTION)
        .focus_group()
        .w_full()
        .min_w(0.)
        .flex_wrap()
        .gap(GAP)
        .on_focus_within_change(|s: &mut App, focused, _| {
            if s.panes.settings.icon_focused != focused {
                s.panes.settings.icon_focused = focused;
            }
        })
        .children(
            AppIcon::ALL
                .into_iter()
                .enumerate()
                .map(|(at, icon)| tile(s, pane, at, icon, icon == picked)),
        )
}

fn tile(s: &InWindow, pane: u64, at: usize, icon: AppIcon, picked: bool) -> El {
    let p = &s.palette;
    let name = words::name(icon);
    let tile = el()
        .key(tile_key(pane, icon))
        .role("radio")
        .label_static(name)
        .help(name)
        .position_in_set(at + 1, AppIcon::ALL.len())
        .checked(picked)
        .focusable(true)
        .focus_selected(picked)
        .keyboard_focus_only()
        .press_on_return()
        .cursor(Cursor::Pointer)
        .size(TILE, TILE)
        .shrink_by(0.)
        .radius(RADIUS_CARD)
        .on_key(move |_: &mut App, ev: &KeyEvent, tx: &mut Tx| arrow(pane, at, ev, tx))
        .on_press(move |s: &mut App, tx: &mut Tx| {
            s.pick_icon(icon);
            // A pointer press returns to the pane, as on the page's other
            // groups; Return and Space leave the keyboard on the tile.
            if tx.press_point().is_some() {
                crate::ui::focus(tx, crate::holder::pane_key(pane));
            }
        });
    let picture = &pictures()[at];
    let tile = if picked {
        // Accent's ring at the tile's edge, on the page's own ground: drawn
        // on the picture, it would be lost on the dark colors.
        tile.border(1., p.picked_rule)
            .border_layout()
            .padding(RING_ROOM)
            .child(
                el().size(PICKED_PICTURE, PICKED_PICTURE)
                    .radius(PICKED_RADIUS)
                    .pixels(picture),
            )
    } else {
        // The hairline lies over the picture, whose own pixels would cover a
        // border of the tile. It is what shows Cream's edge on a light page.
        tile.pixels(picture).child(
            el().size(TILE, TILE)
                .radius(RADIUS_CARD)
                .border(1., p.rule)
                .border_layout(),
        )
    };
    // A scene puts the keyboard on this tile, with its ring, as arrows would.
    if s.panes.settings.scene_focus.as_deref() != Some(icon.word()) {
        return tile;
    }
    tile.on_layout_tx(move |s: &mut App, _, tx| {
        if s.panes.settings.scene_focus.take().is_some() {
            tx.focus(tile_key(pane, icon), true);
        }
    })
}

/// The arrows, Home and End on the tile `at`. In the app's other radio
/// groups an arrow also picks the radio it reaches. In a row this long that
/// would try on every color on the way, so here an arrow only moves and
/// Return, Space or a press picks.
fn arrow(pane: u64, at: usize, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let reach = move |to: usize, tx: &mut Tx| {
        crate::ui::focus(tx, tile_key(pane, AppIcon::ALL[to]));
    };
    let key = match ev.key {
        Key::Left => rules::Key::Left,
        Key::Right => rules::Key::Right,
        Key::Up => rules::Key::Up,
        Key::Down => rules::Key::Down,
        Key::Home => {
            reach(0, tx);
            return true;
        }
        Key::End => {
            reach(AppIcon::ALL.len() - 1, tx);
            return true;
        }
        _ => return false,
    };
    // Where the tiles wrap follows the row's width as it is drawn now.
    tx.read_layout(group_key(pane), move |_: &mut App, drawn, tx| {
        let Some([_, _, width, _]) = drawn else {
            return;
        };
        if let Some(to) = words::step(at, key, words::columns(width, TILE, GAP)) {
            reach(to, tx);
        }
    });
    true
}

/// A color's picture. Automatic has none of its own: it is drawn from the
/// two it stands for ([`automatic`]).
fn file(icon: AppIcon) -> Option<&'static [u8]> {
    macro_rules! picture {
        ($id:literal) => {
            Some(include_bytes!(concat!(
                "../../../assets/icon/colors/",
                $id,
                ".png"
            )))
        };
    }
    match icon {
        AppIcon::Automatic => None,
        AppIcon::Cream => picture!("cream"),
        AppIcon::Sand => picture!("sand"),
        AppIcon::Butter => picture!("butter"),
        AppIcon::Yellow => picture!("yellow"),
        AppIcon::Peach => picture!("peach"),
        AppIcon::Coral => picture!("coral"),
        AppIcon::Pink => picture!("pink"),
        AppIcon::Lilac => picture!("lilac"),
        AppIcon::Sky => picture!("sky"),
        AppIcon::Mint => picture!("mint"),
        AppIcon::Lime => picture!("lime"),
        AppIcon::Grey => picture!("grey"),
        AppIcon::Sunrise => picture!("sunrise"),
        AppIcon::Dawn => picture!("dawn"),
        AppIcon::Lagoon => picture!("lagoon"),
        AppIcon::Night => picture!("night"),
        AppIcon::Black => picture!("black"),
        AppIcon::Plum => picture!("plum"),
    }
}

fn decoded(icon: AppIcon) -> Option<image::RgbaImage> {
    let picture = image::load_from_memory_with_format(file(icon)?, image::ImageFormat::Png)
        .expect("the icon's colors built into the app are pictures");
    Some(picture.into_rgba8())
}

/// Automatic's picture: Butter over the diagonal from the bottom left to the
/// top right, and Night under it. `assets/icon/colors/colors.json` names the
/// two.
fn automatic() -> image::RgbaImage {
    let light = decoded(AppIcon::Butter).expect("Butter has a picture");
    let dark = decoded(AppIcon::Night).expect("Night has a picture");
    let side = light.width() as f32;
    image::RgbaImage::from_fn(light.width(), light.height(), |x, y| {
        // How far the pixel's middle lies under the diagonal, in pixels. The
        // ones the line crosses take a share of both, so it has no steps.
        let under = (x as f32 + y as f32 + 1. - side) / std::f32::consts::SQRT_2;
        let night = (under + 0.5).clamp(0., 1.);
        let (light, dark) = (light.get_pixel(x, y), dark.get_pixel(x, y));
        image::Rgba(std::array::from_fn(|i| {
            (f32::from(light[i]) * (1. - night) + f32::from(dark[i]) * night).round() as u8
        }))
    })
}

/// Every tile's picture, in the tiles' order, decoded once, when the row is
/// first drawn.
fn pictures() -> &'static [Pixels] {
    static MADE: OnceLock<Vec<Pixels>> = OnceLock::new();
    MADE.get_or_init(|| {
        AppIcon::ALL
            .into_iter()
            .map(|icon| {
                let picture = decoded(icon).unwrap_or_else(automatic);
                Pixels::from_rgba(picture.width(), picture.height(), picture.into_raw())
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each color's picture shows that color: its corner is the ground
    /// `colors.json` gives, or its gradient's start. All are two pixels to
    /// a point of the tile.
    #[test]
    fn every_color_has_its_own_picture() {
        let list: serde_json::Value =
            serde_json::from_slice(include_bytes!("../../../assets/icon/colors/colors.json"))
                .unwrap();
        let side = (TILE * 2.) as u32;
        let near = |pixel: &image::Rgba<u8>, hex: &str, off: u8| {
            let hex = u32::from_str_radix(&hex[1..], 16).unwrap().to_be_bytes();
            (0..3).all(|i| pixel[i].abs_diff(hex[i + 1]) <= off)
        };
        for (icon, color) in AppIcon::ALL[1..]
            .iter()
            .zip(list["colors"].as_array().unwrap())
        {
            let picture = decoded(*icon).unwrap_or_else(|| panic!("no picture of {icon:?}"));
            assert_eq!(picture.dimensions(), (side, side), "{icon:?}");
            let corner = picture.get_pixel(1, 1);
            let shows = match color["ground"].as_str() {
                Some(ground) => near(corner, ground, 2),
                None => near(corner, color["gradient"]["from"].as_str().unwrap(), 8),
            };
            assert!(shows, "{icon:?} starts with {corner:?}");
        }
        assert_eq!(pictures().len(), AppIcon::ALL.len());
        assert_eq!(list["automatic"]["light"], AppIcon::Butter.word());
        assert_eq!(list["automatic"]["dark"], AppIcon::Night.word());
        let (split, light, dark) = (
            automatic(),
            decoded(AppIcon::Butter).unwrap(),
            decoded(AppIcon::Night).unwrap(),
        );
        let last = side - 1;
        assert_eq!(split.dimensions(), (side, side));
        assert_eq!(split.get_pixel(1, 1), light.get_pixel(1, 1));
        assert_eq!(split.get_pixel(last, last), dark.get_pixel(last, last));
        assert!(file(AppIcon::Automatic).is_none());
    }
}
