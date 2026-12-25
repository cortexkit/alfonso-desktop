//! Settings' App icon row: its words, how the arrow keys move over its
//! tiles, and which systems show it.

use super::{AppIcon, Key};

pub const LABEL: &str = "App icon";
pub const DESCRIPTION: &str =
    "The color behind Alfonso. Automatic follows light and dark icons where the system has them.";

// Whether each system's Settings shows the row. A system's constant may be
// turned on only once Alfonso can also change the icon the system shows
// while Alfonso is closed (in the Dock, the taskbar or the list of apps).
// Without that part the normal icon would come back at every quit, and the
// pick would look lost.
const MACOS: bool = true;
const WINDOWS: bool = false;
const LINUX: bool = false;

/// Whether this system's Settings shows the row.
pub const fn offered() -> bool {
    if cfg!(target_os = "macos") {
        MACOS
    } else if cfg!(target_os = "windows") {
        WINDOWS
    } else {
        LINUX
    }
}

/// The name beside the row's title, shown over a tile the pointer rests on
/// and spoken by a screen reader.
pub fn name(icon: AppIcon) -> &'static str {
    match icon {
        AppIcon::Automatic => "Automatic",
        AppIcon::Cream => "Cream",
        AppIcon::Sand => "Sand",
        AppIcon::Butter => "Butter",
        AppIcon::Yellow => "Yellow",
        AppIcon::Peach => "Peach",
        AppIcon::Coral => "Coral",
        AppIcon::Pink => "Pink",
        AppIcon::Lilac => "Lilac",
        AppIcon::Sky => "Sky",
        AppIcon::Mint => "Mint",
        AppIcon::Lime => "Lime",
        AppIcon::Grey => "Grey",
        AppIcon::Sunrise => "Sunrise",
        AppIcon::Dawn => "Dawn",
        AppIcon::Lagoon => "Lagoon",
        AppIcon::Night => "Night",
        AppIcon::Black => "Black",
        AppIcon::Plum => "Plum",
    }
}

/// How many tiles of `side` points, `gap` apart, stand on one line of a row
/// `width` points wide. A line always takes at least one.
pub fn columns(width: f32, side: f32, gap: f32) -> usize {
    // Layout rounds widths, so a line that is only just full still counts.
    const ROUNDING: f32 = 0.01;
    (((width + gap + ROUNDING) / (side + gap)).floor() as usize).max(1)
}

/// The tile an arrow key moves to from the tile `at`, with `columns` tiles
/// on a line. Left and Right go through the tiles in their order and on from
/// one end to the other, as in the app's other radio groups. Up and Down go
/// to the tile over or under it. The last line can be shorter: Down from a
/// tile with none under it goes to the last tile. Up from the first line and
/// Down from the last stay. None for any other key.
pub fn step(at: usize, key: Key, columns: usize) -> Option<usize> {
    let count = AppIcon::ALL.len();
    let last = count - 1;
    Some(match key {
        Key::Left => (at + last) % count,
        Key::Right => (at + 1) % count,
        Key::Up => at.checked_sub(columns).unwrap_or(at),
        Key::Down if at / columns == last / columns => at,
        Key::Down => (at + columns).min(last),
        Key::Enter => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_and_words_match_colors_json() {
        let list: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/icon/colors/colors.json"
        )))
        .unwrap();
        let named: Vec<_> = list["colors"]
            .as_array()
            .unwrap()
            .iter()
            .map(|color| {
                (
                    color["id"].as_str().unwrap(),
                    color["name"].as_str().unwrap(),
                )
            })
            .collect();
        let offered = AppIcon::ALL.map(|icon| (icon.word(), name(icon)));
        assert_eq!(offered[0], ("automatic", "Automatic"));
        assert_eq!(offered[1..], named);
    }

    /// The part that changes the icon while Alfonso is closed exists on
    /// macOS only so far.
    #[test]
    fn only_macos_shows_the_row_yet() {
        assert_eq!([MACOS, WINDOWS, LINUX], [true, false, false]);
        assert_eq!(offered(), cfg!(target_os = "macos"));
    }

    #[test]
    fn a_line_holds_as_many_tiles_as_fit_with_their_gaps() {
        assert_eq!(columns(44., 44., 8.), 1);
        assert_eq!(columns(95.9, 44., 8.), 1);
        assert_eq!(columns(96., 44., 8.), 2);
        assert_eq!(columns(616., 44., 8.), 12);
        assert_eq!(columns(10., 44., 8.), 1, "a line never holds none");
    }

    #[test]
    fn the_arrows_move_along_the_tiles_and_over_and_under_by_lines() {
        assert_eq!(step(0, Key::Right, 12), Some(1));
        assert_eq!(step(11, Key::Right, 12), Some(12), "on to the next line");
        assert_eq!(step(18, Key::Right, 12), Some(0));
        assert_eq!(step(0, Key::Left, 12), Some(18));
        assert_eq!(step(3, Key::Down, 12), Some(15));
        assert_eq!(step(15, Key::Up, 12), Some(3));
        assert_eq!(step(9, Key::Down, 12), Some(18), "none under it");
        assert_eq!(step(15, Key::Down, 12), Some(15));
        assert_eq!(step(3, Key::Up, 12), Some(3));
        assert_eq!(step(3, Key::Down, 5), Some(8));
        assert_eq!(step(13, Key::Down, 5), Some(18));
        assert_eq!(step(3, Key::Down, 19), Some(3), "one line");
        assert_eq!(step(3, Key::Enter, 5), None);
    }
}
