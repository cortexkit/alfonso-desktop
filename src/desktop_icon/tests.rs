use std::fs::{File, FileTimes};
use std::time::{Duration, SystemTime};

use super::*;

#[cfg(target_os = "windows")]
const NORMAL: &[u8] = include_bytes!("../../assets/icon/Alfonso.ico");
#[cfg(target_os = "windows")]
const PLUM: &[u8] = include_bytes!("../../assets/icon/windows/colors/Alfonso-plum.ico");

#[cfg(target_os = "linux")]
const NORMAL: &[u8] = include_bytes!("../../assets/icon/linux/alfonso-256.png");
#[cfg(target_os = "linux")]
const PLUM: &[u8] = include_bytes!("../../assets/icon/linux/colors/alfonso-plum-256.png");

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "alfonso-app-icon-{}",
            alfonso_core::wire::outbox::new_id()
        ));
        fs::create_dir_all(path.join("Alfonso")).unwrap();
        Self(path)
    }

    /// The folder that setup makes for the app.
    fn own(&self) -> PathBuf {
        self.0.join("Alfonso")
    }
}

/// The file in setup's own folder.
fn own(folder: PathBuf) -> Place {
    Place {
        path: folder.join(NAME),
        replaces_only: false,
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn live() -> Run {
    Run::classify(false, false, false, false, false)
}

#[test]
fn a_color_replaces_the_setup_icon_and_automatic_restores_it() {
    let folder = Folder::new();
    let path = folder.own().join(NAME);
    fs::write(&path, NORMAL).unwrap();
    for (pick, expected) in [(AppIcon::Plum, PLUM), (AppIcon::Automatic, NORMAL)] {
        let mut refreshed = false;
        show_with(
            live(),
            pick,
            || Some(folder.0.clone()),
            |icon| assert_eq!(icon, pick),
            |_| refreshed = true,
        );
        assert!(refreshed);
        assert_eq!(fs::read(&path).unwrap(), expected);
        assert_eq!(fs::read_dir(folder.own()).unwrap().count(), 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o600);
        }
    }
}

#[test]
fn an_unchanged_pick_neither_writes_nor_refreshes_the_menu() {
    let folder = Folder::new();
    let path = folder.own().join(NAME);
    fs::write(&path, PLUM).unwrap();
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(
            FileTimes::new()
                .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)),
        )
        .unwrap();
    let before = path.metadata().unwrap().modified().unwrap();
    show_with(
        live(),
        AppIcon::Plum,
        || Some(folder.0.clone()),
        |_| (),
        |_| panic!("the icon did not change"),
    );
    assert_eq!(path.metadata().unwrap().modified().unwrap(), before);
}

#[test]
fn a_pick_can_fill_an_existing_folder_but_does_not_create_one() {
    let folder = Folder::new();
    let absent = folder.0.join("absent");
    assert!(!update(&own(absent.clone()), PLUM).unwrap());
    assert!(!absent.exists());
    fs::create_dir(&absent).unwrap();
    assert!(update(&own(absent.clone()), PLUM).unwrap());
    assert_eq!(fs::read(absent.join(NAME)).unwrap(), PLUM);
}

/// The desktop entry names an icon of the person's theme. Only setup puts it
/// there, because only setup takes it away again.
#[cfg(target_os = "linux")]
#[test]
fn a_pick_replaces_the_themes_picture_only_where_setup_put_one() {
    let folder = Folder::new();
    let apps = folder.0.join("icons/hicolor/256x256/apps");
    fs::create_dir_all(&apps).unwrap();
    let themed = apps.join("io.cortexkit.alfonso-desktop.png");
    let pick = |icon| {
        show_with(
            live(),
            icon,
            || Some(folder.0.clone()),
            |_| (),
            refresh_menu,
        );
    };
    pick(AppIcon::Plum);
    assert!(!themed.exists());

    fs::write(&themed, NORMAL).unwrap();
    let theme = File::open(folder.0.join("icons/hicolor")).unwrap();
    let long_ago = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
    theme.set_modified(long_ago).unwrap();
    pick(AppIcon::Plum);
    assert_eq!(fs::read(&themed).unwrap(), PLUM);
    assert_eq!(fs::read(folder.own().join(NAME)).unwrap(), PLUM);
    assert!(theme.metadata().unwrap().modified().unwrap() > long_ago);
    pick(AppIcon::Automatic);
    assert_eq!(fs::read(&themed).unwrap(), NORMAL);
}

#[test]
fn an_obstructed_write_leaves_the_obstruction_and_does_not_refresh() {
    let folder = Folder::new();
    let path = folder.own().join(NAME);
    fs::create_dir(&path).unwrap();
    let occupant = path.join("keep");
    fs::write(&occupant, b"not the icon").unwrap();
    assert!(update(&own(folder.own()), PLUM).is_err());
    let mut shown = false;
    show_with(
        live(),
        AppIcon::Plum,
        || Some(folder.0.clone()),
        |_| shown = true,
        |_| panic!("the file was not replaced"),
    );
    assert!(shown, "the window still gets the pick");
    assert_eq!(fs::read(&occupant).unwrap(), b"not the icon");
    assert_eq!(fs::read_dir(folder.own()).unwrap().count(), 1);
}

#[test]
fn non_desktop_runs_do_not_touch_the_pick_or_its_file() {
    let folder = Folder::new();
    let path = folder.own().join(NAME);
    fs::write(&path, NORMAL).unwrap();
    for run in [
        Run::classify(false, true, false, false, false),
        Run::classify(false, false, true, false, false),
        Run::classify(false, false, false, false, true),
        live().with_setup(true),
    ] {
        show_with(
            run,
            AppIcon::Plum,
            || Some(folder.0.clone()),
            |_| panic!("not a live icon pick"),
            |_| panic!("the menu must not change"),
        );
        assert_eq!(fs::read(&path).unwrap(), NORMAL);
    }
}

#[test]
fn the_window_receives_the_native_picture_or_the_normal_icon() {
    assert_eq!(
        window_icon(AppIcon::Plum),
        rune::AppIcon::Image(PLUM.to_vec())
    );
    #[cfg(target_os = "windows")]
    assert_eq!(window_icon(AppIcon::Automatic), rune::AppIcon::Bundle);
    #[cfg(target_os = "linux")]
    assert_eq!(
        window_icon(AppIcon::Automatic),
        rune::AppIcon::Image(NORMAL.to_vec())
    );
}

#[cfg(target_os = "windows")]
#[test]
fn each_ico_reads_back_with_all_nine_sizes() {
    use image::{ImageFormat, load_from_memory_with_format};

    // Include Automatic, whose normal icon was also supplied as a finished ICO.
    for icon in AppIcon::ALL {
        let ico = picture(icon);
        let read = load_from_memory_with_format(ico, ImageFormat::Ico).unwrap();
        assert_eq!((read.width(), read.height()), (256, 256), "{icon:?}");
        assert_eq!(&ico[..6], &[0, 0, 1, 0, 9, 0], "{icon:?}");
        let sizes = [16, 20, 24, 32, 40, 48, 64, 128, 256];
        let entries = ico[6..6 + 16 * sizes.len()].as_chunks::<16>().0;
        for (entry, side) in entries.iter().zip(sizes) {
            let field = |at| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
            let start = field(12);
            let end = start + field(8);
            let frame = load_from_memory_with_format(&ico[start..end], ImageFormat::Png).unwrap();
            assert_eq!(entry[..2], [side as u8; 2], "{icon:?}");
            assert_eq!((frame.width(), frame.height()), (side, side), "{icon:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn each_png_reads_back_at_256_pixels() {
    use image::{ImageFormat, load_from_memory_with_format};

    for icon in AppIcon::ALL {
        let read = load_from_memory_with_format(picture(icon), ImageFormat::Png).unwrap();
        assert_eq!((read.width(), read.height()), (256, 256), "{icon:?}");
    }
}
