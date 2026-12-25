//! What the setup program goes by: the small Alfonso a person downloads
//! first, the same build as the regular app packed with CortexKit's `ck`
//! ([`crate::instance::is_setup_program`]). It shows the welcome and setup
//! and nothing else. Here are the places it looks at, what they say, and the
//! words of the pages only it has. No process lives here, and only
//! [`stands_in`] looks at the disk.

use std::path::Path;

use crate::doctor::inputs::System;
use crate::stack::Here;

#[cfg(test)]
mod tests;

/// Where the setup program carries its `ck`, from `program`, its own path
/// with links followed: in the bundle's `Contents/Helpers` on macOS, beside
/// the program elsewhere. No other place is ever tried, so a `ck` that isn't
/// the one packed with it never runs. Built for the requested system, not
/// for the compiler's host, so tests cover all three.
pub fn packed_ck(system: System, program: &str) -> Option<String> {
    match system {
        System::MacOs => {
            let (contents, _) = program.rsplit_once("/MacOS/")?;
            contents
                .ends_with(".app/Contents")
                .then(|| format!("{contents}/Helpers/ck"))
        }
        System::Windows => {
            let (folder, _) = program.rsplit_once(['\\', '/'])?;
            Some(format!(r"{folder}\ck.exe"))
        }
        System::Linux => {
            let (folder, _) = program.rsplit_once('/')?;
            Some(format!("{folder}/ck"))
        }
    }
}

/// The folder CortexKit's setup installs the regular app in, which holds
/// that app and nothing else; on macOS the bundle itself. `data_home` is
/// LOCALAPPDATA on Windows and XDG_DATA_HOME on Linux; macOS uses only
/// `home`. None when the folder it is made from isn't known.
pub fn app_folder(system: System, data_home: Option<&str>, home: Option<&str>) -> Option<String> {
    let data_home = data_home.filter(|dir| !dir.is_empty());
    let home = home
        .filter(|dir| !dir.is_empty())
        .map(|dir| dir.trim_end_matches('/'));
    match system {
        System::MacOs => Some(format!("{}/Applications/Alfonso.app", home?)),
        System::Windows => {
            let local = data_home?.trim_end_matches(['\\', '/']);
            Some(format!(r"{local}\Programs\Alfonso"))
        }
        System::Linux => {
            let data = match data_home {
                Some(dir) => dir.trim_end_matches('/').to_owned(),
                None => format!("{}/.local/share", home?),
            };
            Some(format!("{data}/cortexkit/apps/alfonso-desktop"))
        }
    }
}

/// What is there once the regular app is installed: the bundle on macOS, its
/// main program in [`app_folder`] elsewhere.
pub fn app_place(system: System, data_home: Option<&str>, home: Option<&str>) -> Option<String> {
    let folder = app_folder(system, data_home, home)?;
    Some(match system {
        System::MacOs => folder,
        System::Windows => format!(r"{folder}\Alfonso.exe"),
        System::Linux => format!("{folder}/alfonso-desktop"),
    })
}

/// Whether `program`, a path with links followed, stands in the regular
/// app's `folder`. The CortexKit service recognises that app by its path on
/// Windows and Linux, so the setup program must never run from there.
pub fn stands_in(program: &Path, folder: &Path) -> bool {
    std::fs::canonicalize(folder).is_ok_and(|folder| program.starts_with(folder))
}

/// What the setup program opens on. `installed` is what the files say of
/// CortexKit on this computer ([`crate::stack::hint`]), `packed` whether the
/// program still has its own `ck`, `misplaced` whether it stands in the
/// regular app's folder ([`stands_in`]), where it does nothing. The welcome
/// reads the answer as it does in the regular app: [`Here::NotSetUp`] offers
/// setup and [`Here::NotInstalled`] says it can't run. [`Here::Unknown`] is
/// a computer that looks set up already.
pub fn hint(installed: Here, packed: bool, misplaced: bool) -> Here {
    if misplaced {
        return Here::NotInstalled;
    }
    match (installed, packed) {
        // Not set up yet. Whether an installed `ck` was found makes no
        // difference, since setup runs only the packed one.
        (Here::NotInstalled | Here::NotSetUp, true) => Here::NotSetUp,
        (Here::NotInstalled | Here::NotSetUp, false) => Here::NotInstalled,
        (installed, _) => installed,
    }
}

/// Under the welcome's disabled button when the download has lost its `ck`
/// or was copied into the regular app's folder.
pub const INCOMPLETE: &str = "This download is incomplete. Download Alfonso Setup again.";

/// The title of the page on a computer that already has CortexKit: setup's
/// own word for having finished.
pub const ALREADY: &str = "CortexKit is set up";
/// Its sentence when the regular app is installed too.
pub const NOTHING_MORE: &str = "There is nothing more to set up on this computer.";
/// Its sentence when CortexKit was set up without the app.
pub const NO_ALFONSO: &str = "Alfonso isn't on this computer yet.";
/// The button that adds the app ([`super::inputs::Entry::Alfonso`]).
pub const INSTALL_ALFONSO: &str = "Install Alfonso";

/// Shown where the installed `ck` is needed and isn't there, can't be
/// started or is too old. The packed one never takes its place without a
/// press: the button under this sentence starts the ordinary first install.
pub const NOT_COMPLETE: &str = "CortexKit isn't complete on this computer. Set it up again.";
