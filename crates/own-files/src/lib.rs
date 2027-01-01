//! Where the files that come with the app are installed: its PDF renderer and
//! other helper programs, its license texts, the macOS Dock plug-in.
//!
//! Only the app's own place decides: never a document, a setting, the current
//! folder or a search of `PATH`. Where a file should be and isn't, there is
//! no other copy to fall back on, and what needs it is unavailable.
//!
//! On Linux Subconscious starts the app from a copy in memory, so that the
//! program it checked is the one that runs. Such a process can't name its own
//! file, and looks in the one folder setup installs the app in.

use std::path::{Path, PathBuf};

/// Where the file `name` that comes with this running app should be: in
/// `bundled`, a folder of the bundle's `Contents`, when the app runs from a
/// macOS app bundle, otherwise beside the program. None when the app's
/// program isn't a file it can name and there is no folder it is installed in.
pub fn installed(bundled: &str, name: &str) -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| installed_with(&exe, bundled, name))
        .or_else(|| Some(setup_folder()?.join(name)))
}

/// The folder setup installs the app in on Linux; none elsewhere, where the
/// app always runs from its own file.
fn setup_folder() -> Option<PathBuf> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let data = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from);
    setup_folder_in(data, std::env::home_dir())
}

/// [`setup_folder`] for these two folders of the person. `data`, their
/// XDG_DATA_HOME, counts only as a whole path, as its specification says.
fn setup_folder_in(data: Option<PathBuf>, home: Option<PathBuf>) -> Option<PathBuf> {
    let data = data
        .filter(|data| data.is_absolute())
        .or_else(|| Some(home?.join(".local/share")))?;
    Some(data.join("cortexkit/apps/alfonso-desktop"))
}

/// [`installed`] for the app program `exe`, after following any links to
/// the real program, so a link to the app elsewhere still finds what is
/// installed beside it. None when `exe` isn't a real file.
fn installed_with(exe: &Path, bundled: &str, name: &str) -> Option<PathBuf> {
    let exe = std::fs::canonicalize(exe).ok()?;
    beside_program(&exe, cfg!(target_os = "macos"), bundled, name)
}

/// Where to find a file for a known real program path, without touching disk.
/// Release checks use it for paths inside ZIPs made for another system.
pub fn beside_program(exe: &Path, macos: bool, bundled: &str, name: &str) -> Option<PathBuf> {
    let folder = exe.parent()?;
    if macos && let Some(contents) = bundle_contents(folder) {
        return Some(contents.join(bundled).join(name));
    }
    Some(folder.join(name))
}

/// The bundle's `Contents` folder when `folder` is the `Contents/MacOS`
/// folder of a `.app` bundle, which holds its main program.
fn bundle_contents(folder: &Path) -> Option<&Path> {
    let contents = folder.parent()?;
    let bundle = contents.parent()?;
    let named = |path: &Path, name: &str| path.file_name().is_some_and(|n| n == name);
    let is_app = bundle
        .extension()
        .is_some_and(|extension| extension == "app");
    (named(folder, "MacOS") && named(contents, "Contents") && is_app).then_some(contents)
}

#[cfg(test)]
mod tests;
