//! Which system this is and the folders CortexKit's setup installs things
//! under, for the programs the app looks for and starts.

use alfonso_core::doctor::inputs::System;

pub(crate) const SYSTEM: System = if cfg!(windows) {
    System::Windows
} else if cfg!(target_os = "macos") {
    System::MacOs
} else {
    System::Linux
};

/// The two folders the installed programs' places are made from: the data
/// folder (LOCALAPPDATA on Windows, XDG_DATA_HOME elsewhere), if the system
/// names one, and the home folder.
pub(crate) fn homes() -> (Option<String>, Option<String>) {
    let data_home = if cfg!(windows) {
        "LOCALAPPDATA"
    } else {
        "XDG_DATA_HOME"
    };
    (std::env::var(data_home).ok(), std::env::var("HOME").ok())
}
