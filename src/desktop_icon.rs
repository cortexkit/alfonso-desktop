//! The picked icon for Windows and Linux windows and the file setup's entry names.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use alfonso_core::{appearance::AppIcon, log_line, saved_copies};

use crate::instance::Run;

#[cfg(target_os = "windows")]
const NAME: &str = "app-icon.ico";
#[cfg(target_os = "linux")]
const NAME: &str = "app-icon.png";

/// The icon's name in the person's icon theme, which setup's desktop entry
/// gives instead of a file. A desktop such as GNOME keeps the picture of a
/// fixed file until the person signs in again; that of a name it reads anew
/// when the app is opened the next time.
#[cfg(target_os = "linux")]
const THEMED: &str = "io.cortexkit.alfonso-desktop.png";

/// A file that may hold the picked icon.
struct Place {
    path: PathBuf,
    /// Setup has to have put a picture there before; otherwise only its folder
    /// has to be there. The theme's folder belongs to every program.
    replaces_only: bool,
}

/// Where the pick goes, below the person's data folder.
fn places(data: &Path) -> Vec<Place> {
    vec![
        Place {
            path: data.join("Alfonso").join(NAME),
            replaces_only: false,
        },
        #[cfg(target_os = "linux")]
        Place {
            path: theme(data).join("256x256/apps").join(THEMED),
            replaces_only: true,
        },
    ]
}

#[cfg(target_os = "linux")]
fn theme(data: &Path) -> PathBuf {
    data.join("icons/hicolor")
}

/// A copy that doesn't apply a pick still uses the normal icon, not the
/// desktop entry's picture, which could be the regular app's picked color.
#[cfg(target_os = "linux")]
pub(crate) fn start_default(run: Run) {
    if run.desktop(|| ()).is_none() {
        show_window(AppIcon::Automatic);
    }
}

/// The same choice for open and future windows, and the menu entry after quit.
pub(crate) fn show(run: Run, icon: AppIcon) {
    show_with(run, icon, dirs::data_local_dir, show_window, refresh_menu);
}

fn show_with(
    run: Run,
    icon: AppIcon,
    data: impl FnOnce() -> Option<PathBuf>,
    window: impl FnOnce(AppIcon),
    changed: impl FnOnce(&Path),
) {
    run.desktop(|| {
        window(icon);
        let Some(data) = data() else { return };
        let mut any = false;
        for place in places(&data) {
            match update(&place, picture(icon)) {
                Ok(written) => any |= written,
                Err(error) => {
                    log_line!("app icon: couldn't write {}: {error}", place.path.display())
                }
            }
        }
        if any {
            changed(&data);
        }
    });
}

fn show_window(icon: AppIcon) {
    if let Err(error) = rune::set_app_icon_choice(window_icon(icon)) {
        log_line!("app icon: couldn't show {}: {error}", icon.word());
    }
}

fn window_icon(icon: AppIcon) -> rune::AppIcon {
    // On Windows Rune can use the native icon resource for Automatic. On Linux
    // Bundle would leave only the desktop entry, which can still name an old pick.
    #[cfg(target_os = "windows")]
    if icon == AppIcon::Automatic {
        return rune::AppIcon::Bundle;
    }
    rune::AppIcon::Image(picture(icon).to_vec())
}

/// Don't make a folder or a themed picture that setup hasn't made, or replace
/// a file already holding the pick. `write_picked` makes the new file private and renames it
/// into place only after all of it has been written.
fn update(place: &Place, bytes: &[u8]) -> io::Result<bool> {
    let path = &place.path;
    let folder = path.parent().expect("a place is a file in a folder");
    if !folder.try_exists()? {
        return Ok(false);
    }
    match path.symlink_metadata() {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::other("the icon path is not a regular file"));
        }
        Ok(metadata) if metadata.len() == bytes.len() as u64 && fs::read(path)? == bytes => {
            return Ok(false);
        }
        Ok(_) => (),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            if place.replaces_only {
                return Ok(false);
            }
        }
        Err(error) => return Err(error),
    }
    saved_copies::write_picked(path, bytes)?;
    Ok(true)
}

/// A desktop that keeps a list of the theme's pictures reads them anew once the
/// theme's folder is newer than its list.
#[cfg(target_os = "linux")]
fn refresh_menu(data: &Path) {
    let theme = theme(data);
    let touched =
        fs::File::open(&theme).and_then(|folder| folder.set_modified(std::time::SystemTime::now()));
    if let Err(error) = touched
        && error.kind() != io::ErrorKind::NotFound
    {
        log_line!("app icon: couldn't touch {}: {error}", theme.display());
    }
}

#[cfg(target_os = "windows")]
fn refresh_menu(_: &Path) {
    use std::{ffi::c_void, ptr};

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn SHChangeNotify(event: i32, flags: u32, first: *const c_void, second: *const c_void);
    }
    const SHCNE_ASSOCCHANGED: i32 = 1 << 27;
    const SHCNF_IDLIST: u32 = 0;
    // SAFETY: For an association change the shell takes no item pointers.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, ptr::null(), ptr::null()) };
}

/// Each system carries only its own finished artwork. Linux can use it even
/// when the app starts from memory, with no executable beside it.
fn picture(icon: AppIcon) -> &'static [u8] {
    #[cfg(target_os = "windows")]
    const NORMAL: &[u8] = include_bytes!("../assets/icon/Alfonso.ico");
    #[cfg(target_os = "linux")]
    const NORMAL: &[u8] = include_bytes!("../assets/icon/linux/alfonso-256.png");

    macro_rules! color {
        ($id:literal) => {{
            #[cfg(target_os = "windows")]
            {
                include_bytes!(concat!(
                    "../assets/icon/windows/colors/Alfonso-",
                    $id,
                    ".ico"
                ))
            }
            #[cfg(target_os = "linux")]
            {
                include_bytes!(concat!(
                    "../assets/icon/linux/colors/alfonso-",
                    $id,
                    "-256.png"
                ))
            }
        }};
    }

    match icon {
        AppIcon::Automatic => NORMAL,
        AppIcon::Cream => color!("cream"),
        AppIcon::Sand => color!("sand"),
        AppIcon::Butter => color!("butter"),
        AppIcon::Yellow => color!("yellow"),
        AppIcon::Peach => color!("peach"),
        AppIcon::Coral => color!("coral"),
        AppIcon::Pink => color!("pink"),
        AppIcon::Lilac => color!("lilac"),
        AppIcon::Sky => color!("sky"),
        AppIcon::Mint => color!("mint"),
        AppIcon::Lime => color!("lime"),
        AppIcon::Grey => color!("grey"),
        AppIcon::Sunrise => color!("sunrise"),
        AppIcon::Dawn => color!("dawn"),
        AppIcon::Lagoon => color!("lagoon"),
        AppIcon::Night => color!("night"),
        AppIcon::Black => color!("black"),
        AppIcon::Plum => color!("plum"),
    }
}

#[cfg(test)]
mod tests;
