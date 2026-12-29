//! Where windows reopen and what stays in the file when a window changes.

use std::io;
use std::path::{Path, PathBuf};

mod records;
pub use records::{
    FieldLeft, KeyboardLeft, WaylandSize, WindowRecord, WindowRecords, WindowRegistry,
};

/// A window's width and height in points when nothing is saved.
pub const DEFAULT_SIZE: (f32, f32) = (1280., 820.);

/// The smallest window width and height in points.
pub const MIN_SIZE: (f32, f32) = (980., 640.);

/// The filename in each app's own configuration folder.
pub const FILE_NAME: &str = "window.json";

/// How far down and right a new window opens, so it doesn't hide the old one exactly.
const CASCADE: f32 = 28.;

/// Where a window was left.
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Clone)]
pub struct Saved {
    /// The app's name for the display, matched without regard to letter case.
    pub display: String,
    /// The window's bounds in the app's coordinate system. Absent means centred at the default size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<SavedBounds>,
    /// Whether the window filled the display. Older files that omit this open windowed.
    #[serde(default)]
    pub maximized: bool,
}

/// A rectangle in the coordinate system of the app using it.
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Clone, Copy)]
pub struct SavedBounds {
    /// Left edge.
    pub x: f32,
    /// Top edge.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

/// The complete contents of an app's saved window file.
/// Use [`WindowRecords`] to preserve each window's choices.
#[derive(serde::Serialize, serde::Deserialize, Debug, Default, PartialEq)]
pub struct SavedWindows {
    /// The saved windows, in the order they opened.
    pub windows: Vec<SavedWindow>,
}

/// The view and, when known, the place a window was left in.
#[derive(serde::Serialize, serde::Deserialize, Debug, PartialEq, Clone)]
pub struct SavedWindow {
    /// Where the window was. Without a place it opens centred on the primary display.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Saved>,
    /// The name of the view it showed.
    pub view: String,
}

fn file(dir: &Path) -> PathBuf {
    dir.join(FILE_NAME)
}

impl SavedWindows {
    /// Reads the saved windows. A missing file is normal; an unreadable one is reported once.
    /// Either leaves the list empty so [`initial`] supplies the ordinary opening.
    pub fn read(dir: Option<&Path>, report: impl FnOnce(&str)) -> Self {
        read_snapshot(dir, report)
    }

    /// Writes the windows to the app's configuration folder, creating it if needed.
    pub fn write(&self, dir: &Path) -> std::io::Result<()> {
        write_snapshot(dir, |out| Ok(serde_json::to_writer_pretty(out, self)?))
    }
}

fn read_snapshot<T: serde::de::DeserializeOwned + Default>(
    dir: Option<&Path>,
    report: impl FnOnce(&str),
) -> T {
    let Some(dir) = dir else {
        return T::default();
    };
    let error = match std::fs::read_to_string(file(dir)) {
        Ok(text) => match serde_json::from_str(&text) {
            Ok(saved) => return saved,
            Err(error) => error.to_string(),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => return T::default(),
        Err(error) => error.to_string(),
    };
    report(&format!(
        "{FILE_NAME} could not be read ({error}); opening one window, centred"
    ));
    T::default()
}

fn write_snapshot(
    dir: &Path,
    write: impl FnOnce(&mut Vec<u8>) -> io::Result<()>,
) -> io::Result<()> {
    crate::snapshot::write(dir, FILE_NAME, write)
}

/// A connected display that can be matched to a saved name.
pub struct Display {
    /// The name the app saves for the display.
    pub name: String,
    /// The whole display in points, used to check whether a saved size fits.
    pub bounds: SavedBounds,
    /// The usable rectangle in points, used when opening in the centre.
    pub visible_bounds: SavedBounds,
}

/// A window to open: on which display, where, and on which view.
#[derive(Debug, PartialEq)]
pub struct Opening {
    /// Index into the given displays, or none to open on the primary display.
    pub display: Option<usize>,
    /// The window's rectangle in points, before applying the filled state.
    pub bounds: SavedBounds,
    /// Whether the window opens maximized.
    pub maximized: bool,
    /// The view to show; none shows the first.
    pub view: Option<String>,
}

/// The windows to open at launch: every saved one, or else one window
/// centred in the primary display's usable rectangle.
pub fn initial(
    saved: SavedWindows,
    displays: &[Display],
    primary_visible_bounds: Option<SavedBounds>,
) -> Vec<Opening> {
    if saved.windows.is_empty() {
        return vec![Opening {
            display: None,
            bounds: centred(primary_visible_bounds),
            maximized: false,
            view: None,
        }];
    }
    saved
        .windows
        .into_iter()
        .map(|window| {
            let (display, bounds, maximized) =
                resolve(window.place.as_ref(), displays, primary_visible_bounds);
            Opening {
                display,
                bounds,
                maximized,
                view: Some(window.view),
            }
        })
        .collect()
}

fn centred(room: Option<SavedBounds>) -> SavedBounds {
    let (width, height) = DEFAULT_SIZE;
    let Some(room) = room else {
        return SavedBounds {
            x: 0.,
            y: 0.,
            width,
            height,
        };
    };
    let width = width.min(room.width);
    let height = height.min(room.height);
    SavedBounds {
        x: room.x + room.width / 2. - width / 2.,
        y: room.y + room.height / 2. - height / 2.,
        width,
        height,
    }
}

fn resolve(
    saved: Option<&Saved>,
    displays: &[Display],
    primary_visible_bounds: Option<SavedBounds>,
) -> (Option<usize>, SavedBounds, bool) {
    let Some(saved) = saved else {
        return (None, centred(primary_visible_bounds), false);
    };
    let Some((index, display)) = displays
        .iter()
        .enumerate()
        .find(|(_, display)| display.name.eq_ignore_ascii_case(&saved.display))
    else {
        return (None, centred(primary_visible_bounds), false);
    };
    let room = display.bounds;
    let bounds = match saved.bounds {
        // The size must still fit, but the saved origin is kept as it was.
        Some(b)
            if b.width >= MIN_SIZE.0
                && b.height >= MIN_SIZE.1
                && b.width <= room.width
                && b.height <= room.height =>
        {
            b
        }
        _ => centred(Some(display.visible_bounds)),
    };
    (Some(index), bounds, saved.maximized)
}

/// Offsets a new window down and right from another at the same size,
/// clamping its origin to the display so a window that fits stays on it.
pub fn next_to(from: SavedBounds, room: Option<SavedBounds>) -> SavedBounds {
    let mut x = from.x + CASCADE;
    let mut y = from.y + CASCADE;
    if let Some(room) = room {
        let right = room.x + room.width - from.width;
        let bottom = room.y + room.height - from.height;
        x = x.min(right).max(room.x);
        y = y.min(bottom).max(room.y);
    }
    SavedBounds { x, y, ..from }
}

/// Every open window, in the order it opened.
/// Use [`WindowRegistry`] for complete records and tracking keyboard focus.
#[derive(Default)]
pub struct Windows {
    open: Vec<(u64, SavedWindow)>,
}

impl Windows {
    /// How many windows are open.
    pub fn count(&self) -> usize {
        self.open.len()
    }

    /// Records that the window with this id opened, with its place and view.
    pub fn opened(&mut self, id: u64, place: Option<Saved>, view: &str) {
        self.open.push((
            id,
            SavedWindow {
                place,
                view: view.to_string(),
            },
        ));
    }

    /// Records where the window with this id is now. Returns whether it was found.
    pub fn moved(&mut self, id: u64, place: Option<Saved>) -> bool {
        self.update(id, |open| open.place = place)
    }

    /// Records the view the window with this id now shows. Returns whether it was found.
    pub fn showed(&mut self, id: u64, view: &str) -> bool {
        self.update(id, |open| open.view = view.to_string())
    }

    /// Forgets a closed window, keeping the last one so it reopens on the next launch.
    pub fn closed(&mut self, id: u64) {
        if self.open.len() > 1 {
            self.open.retain(|(open_id, _)| *open_id != id);
        }
    }

    /// Takes a copy of the entries to write, without their runtime ids.
    pub fn saved(&self) -> SavedWindows {
        SavedWindows {
            windows: self.open.iter().map(|(_, window)| window.clone()).collect(),
        }
    }

    fn update(&mut self, id: u64, change: impl FnOnce(&mut SavedWindow)) -> bool {
        self.open
            .iter_mut()
            .find(|(open_id, _)| *open_id == id)
            .map(|(_, open)| change(open))
            .is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_naming_only_the_display_opens_windowed_and_centred() {
        let saved: SavedWindows = serde_json::from_str(
            r#"{"windows": [{"place": {"display": "0E2A7C1D-0000-4000-8000-000000000001"}, "view": "Fleet"}]}"#,
        )
        .unwrap();
        let place = saved.windows[0].place.as_ref().unwrap();
        assert_eq!(place.bounds, None);
        assert!(!place.maximized);
        assert_eq!(saved.windows[0].view, "Fleet");
    }

    #[test]
    fn saved_windows_read_back_as_written_in_their_order() {
        let window = |view: &str, x: f32| SavedWindow {
            place: Some(Saved {
                display: "0e2a7c1d-0000-4000-8000-000000000001".into(),
                bounds: Some(SavedBounds {
                    x,
                    y: 80.,
                    width: 1280.,
                    height: 820.,
                }),
                maximized: false,
            }),
            view: view.into(),
        };
        let saved = SavedWindows {
            windows: vec![window("Focus", 120.), window("Fleet", 1400.)],
        };
        let text = serde_json::to_string(&saved).unwrap();
        assert_eq!(serde_json::from_str::<SavedWindows>(&text).unwrap(), saved);
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> SavedBounds {
        SavedBounds {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn todays_file_reopens_the_same_windows_in_order() {
        let dir = std::env::temp_dir().join(format!("alfonso-placement-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("window.json"), r#"{"windows":[
            {"place":{"display":"0E2A7C1D-0000-4000-8000-000000000001","bounds":{"x":2048,"y":40,"width":1256,"height":802},"maximized":true},"view":"Work"},
            {"place":{"display":"0e2a7c1d-0000-4000-8000-000000000001"},"view":"Fleet"},
            {"view":"Focus"}
        ]}"#).unwrap();
        let saved = SavedWindows::read(Some(&dir), |line| panic!("{line}"));
        std::fs::remove_dir_all(&dir).unwrap();
        let display = Display {
            name: "0e2a7c1d-0000-4000-8000-000000000001".into(),
            bounds: rect(2000., 0., 1500., 1000.),
            visible_bounds: rect(2000., 20., 1500., 980.),
        };
        assert_eq!(
            initial(saved, &[display], Some(rect(0., 20., 1920., 1060.))),
            [
                Opening {
                    display: Some(0),
                    bounds: rect(2048., 40., 1256., 802.),
                    maximized: true,
                    view: Some("Work".into())
                },
                Opening {
                    display: Some(0),
                    bounds: rect(2110., 100., 1280., 820.),
                    maximized: false,
                    view: Some("Fleet".into())
                },
                Opening {
                    display: None,
                    bounds: rect(320., 140., 1280., 820.),
                    maximized: false,
                    view: Some("Focus".into())
                },
            ],
        );
    }

    #[test]
    fn bounds_larger_than_the_display_open_centred_on_it() {
        let room = rect(2000., 0., 1600., 1000.);
        let displays = [Display {
            name: "Side".into(),
            bounds: room,
            visible_bounds: room,
        }];
        let saved = SavedWindows {
            windows: vec![SavedWindow {
                place: Some(Saved {
                    display: "Side".into(),
                    bounds: Some(rect(2000., 0., 1680., 860.)),
                    maximized: false,
                }),
                view: "Fleet".into(),
            }],
        };
        let opening = &initial(saved, &displays, None)[0];
        assert_eq!(opening.display, Some(0));
        assert_eq!(opening.bounds, rect(2160., 90., 1280., 820.));
    }

    #[test]
    fn a_cascaded_window_stays_inside_the_display_edge() {
        let room = rect(-1600., 0., 1600., 1000.);
        assert_eq!(
            next_to(rect(-1000., 178., 980., 810.), Some(room)),
            rect(-980., 190., 980., 810.)
        );
        assert_eq!(next_to(room, Some(room)), room);
    }

    #[test]
    fn windows_keep_their_order_and_the_last_closed_window_reopens() {
        let mut windows = Windows::default();
        windows.opened(2, None, "Fleet");
        windows.opened(1, None, "Work");
        let place = Some(Saved {
            display: "Side".into(),
            bounds: Some(rect(100., 200., 1280., 820.)),
            maximized: false,
        });
        assert!(windows.moved(1, place.clone()));
        assert!(windows.showed(1, "Focus"));
        assert!(!windows.showed(3, "Unknown"));
        let focus = SavedWindow {
            place,
            view: "Focus".into(),
        };
        assert_eq!(
            windows.saved().windows,
            [
                SavedWindow {
                    place: None,
                    view: "Fleet".into()
                },
                focus.clone()
            ]
        );
        windows.closed(2);
        windows.closed(1);
        assert_eq!(windows.count(), 1);
        assert_eq!(windows.saved().windows, [focus]);
    }
}
