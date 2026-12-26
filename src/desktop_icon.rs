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
    show_with(
        run,
        icon,
        || dirs::data_local_dir().map(|data| data.join("Alfonso")),
        show_window,
        refresh_menu,
    );
}

fn show_with(
    run: Run,
    icon: AppIcon,
    folder: impl FnOnce() -> Option<PathBuf>,
    window: impl FnOnce(AppIcon),
    changed: impl FnOnce(),
) {
    run.desktop(|| {
        window(icon);
        if let Some(folder) = folder() {
            match update(&folder, picture(icon)) {
                Ok(true) => changed(),
                Ok(false) => (),
                Err(error) => log_line!(
                    "app icon: couldn't write {}: {error}",
                    folder.join(NAME).display()
                ),
            }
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

/// Don't make a folder that setup hasn't made, or replace a file already
/// holding the pick. `write_picked` makes the new file private and renames it
/// into place only after all of it has been written.
fn update(folder: &Path, bytes: &[u8]) -> io::Result<bool> {
    if !folder.try_exists()? {
        return Ok(false);
    }
    let path = folder.join(NAME);
    match path.symlink_metadata() {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::other("the icon path is not a regular file"));
        }
        Ok(metadata) if metadata.len() == bytes.len() as u64 && fs::read(&path)? == bytes => {
            return Ok(false);
        }
        Ok(_) => (),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error),
    }
    saved_copies::write_picked(&path, bytes)?;
    Ok(true)
}

#[cfg(target_os = "linux")]
fn refresh_menu() {}

#[cfg(target_os = "windows")]
fn refresh_menu() {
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
