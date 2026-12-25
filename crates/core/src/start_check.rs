//! What a Linux system must have before Alfonso can open a window there, and
//! what is said when some of it is missing.
//!
//! The app's downloads leave out the libraries that have to fit the system
//! they run on: those that talk to the window system, and the Vulkan graphics
//! driver. A lean installation can lack them. The app looks for them at its
//! start (`src/linux_startup.rs`); this module holds the list, the packages
//! they come in and the words, so that all of it is tested without a system.

use serde::Serialize;

/// The exit code of a start that ended because a package is missing: "there
/// is something wrong with the configuration" (`EX_CONFIG` in `sysexits.h`).
pub const PACKAGE_MISSING_EXIT: i32 = 78;

/// A library the window library loads by its name while the app runs, so
/// that the system's own program loader doesn't ask for it at the start.
#[derive(Debug, PartialEq, Eq)]
pub struct Library {
    /// The names it is looked for under, in the order the window library
    /// tries them. The first one is the file the packages hold.
    pub names: &'static [&'static str],
    packages: Packages,
}

/// The names of one package, for the two families of systems a command can
/// be given for.
#[derive(Debug, PartialEq, Eq)]
struct Packages {
    apt: &'static str,
    dnf: &'static str,
}

// Every package name here was looked up on 24 December 2026 by the file it
// holds. For apt: the file lists of Debian 12 and Ubuntu 24.04,
// https://packages.debian.org/bookworm/amd64/<package>/filelist and
// https://packages.ubuntu.com/noble/amd64/<package>/filelist. For dnf: what
// the packages of Rocky Linux 9 (AppStream) and Fedora 45 say they provide,
// in `repodata/*-primary.xml` of
// https://download.rockylinux.org/pub/rocky/9/AppStream/x86_64/os/ and
// https://dl.fedoraproject.org/pub/fedora/linux/releases/45/Everything/x86_64/os/.
const X11: Library = Library {
    names: &["libX11.so.6", "libX11.so"],
    packages: Packages {
        apt: "libx11-6",
        dnf: "libX11",
    },
};
const XCURSOR: Library = Library {
    names: &["libXcursor.so.1", "libXcursor.so"],
    packages: Packages {
        apt: "libxcursor1",
        dnf: "libXcursor",
    },
};
const X11_XCB: Library = Library {
    names: &["libX11-xcb.so.1", "libX11-xcb.so"],
    packages: Packages {
        apt: "libx11-xcb1",
        dnf: "libX11-xcb",
    },
};
const XINPUT: Library = Library {
    names: &["libXi.so.6", "libXi.so"],
    packages: Packages {
        apt: "libxi6",
        dnf: "libXi",
    },
};
const XCB: Library = Library {
    names: &["libxcb.so.1"],
    packages: Packages {
        apt: "libxcb1",
        dnf: "libxcb",
    },
};
const XKBCOMMON: Library = Library {
    names: &["libxkbcommon.so.0", "libxkbcommon.so"],
    packages: Packages {
        apt: "libxkbcommon0",
        dnf: "libxkbcommon",
    },
};
const XKBCOMMON_X11: Library = Library {
    names: &["libxkbcommon-x11.so.0", "libxkbcommon-x11.so"],
    packages: Packages {
        apt: "libxkbcommon-x11-0",
        dnf: "libxkbcommon-x11",
    },
};
const WAYLAND_CLIENT: Library = Library {
    names: &["libwayland-client.so.0", "libwayland-client.so"],
    packages: Packages {
        apt: "libwayland-client0",
        dnf: "libwayland-client",
    },
};
const VULKAN_DRIVER: Packages = Packages {
    apt: "mesa-vulkan-drivers",
    dnf: "mesa-vulkan-drivers",
};

/// The system that shows windows in the person's session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowSystem {
    Wayland,
    X11,
}

impl WindowSystem {
    /// The one the window library (winit 0.30.13) will use, by the rule of
    /// its `EventLoop::new` for Linux: Wayland first, because a Wayland
    /// session usually offers X11 as well, and an empty variable counts as
    /// none. Rune doesn't make winit take one or the other. `None` where the
    /// session names neither, as over SSH: there no window can open.
    pub fn of_session(variable: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let set = |name| variable(name).is_some_and(|value| !value.is_empty());
        if set("WAYLAND_DISPLAY") || set("WAYLAND_SOCKET") {
            Some(Self::Wayland)
        } else if set("DISPLAY") {
            Some(Self::X11)
        } else {
            None
        }
    }

    /// Every library winit loads by name to open a window there.
    ///
    /// On X11 `XConnection::new` opens the first four through `x11-dl`
    /// 2.21.0 and hands the connection to `x11rb` 0.13.2, which opens libxcb;
    /// the keyboard needs the two of `xkbcommon-dl` 0.4.2. On Wayland
    /// `wayland-sys` 0.31.11 opens libwayland-client and the keyboard needs
    /// libxkbcommon.
    pub fn libraries(self) -> &'static [Library] {
        match self {
            Self::Wayland => &[WAYLAND_CLIENT, XKBCOMMON],
            Self::X11 => &[X11, XCURSOR, X11_XCB, XINPUT, XCB, XKBCOMMON, XKBCOMMON_X11],
        }
    }
}

/// Something the system lacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    Library(&'static Library),
    VulkanDriver,
}

impl Missing {
    fn packages(self) -> &'static Packages {
        match self {
            Self::Library(library) => &library.packages,
            Self::VulkanDriver => &VULKAN_DRIVER,
        }
    }

    /// What it is called where no package can be named.
    fn name(self) -> &'static str {
        match self {
            Self::Library(library) => library.names[0],
            Self::VulkanDriver => "a Vulkan graphics driver",
        }
    }
}

/// Why Rune found no Vulkan driver to draw with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DriverTrouble {
    NotInstalled,
    /// One is installed, but it can't draw into a window here. Installing
    /// the package again may not help, so nothing says that one is missing.
    Unusable,
}

impl DriverTrouble {
    /// Read from the words of Rune's error, which has no kinds. The first
    /// says that no driver is registered with the system, the second that
    /// what is registered has no library file. An error in other words counts
    /// as a driver that doesn't work, so that no command is given which might
    /// not help.
    pub fn of_error(error: &str) -> Self {
        let not_installed = [
            "no root-owned driver manifest",
            "no applicable manifest with a trusted system ICD library",
        ];
        if not_installed.iter().any(|words| error.contains(words)) {
            Self::NotInstalled
        } else {
            Self::Unusable
        }
    }
}

/// The program that installs packages on the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Installer {
    Apt,
    Dnf,
}

impl Installer {
    /// By the text of `/etc/os-release`: the system's own name (`ID`), then
    /// the systems it is made from (`ID_LIKE`), the nearest first.
    fn of(os_release: &str) -> Option<Self> {
        ["ID", "ID_LIKE"]
            .into_iter()
            .filter_map(|key| value(os_release, key))
            .flat_map(str::split_whitespace)
            .find_map(|system| match system {
                "debian" | "ubuntu" => Some(Self::Apt),
                "fedora" | "rhel" | "centos" => Some(Self::Dnf),
                _ => None,
            })
    }

    fn command(self, missing: &[Missing]) -> String {
        let mut command = match self {
            Self::Apt => "sudo apt install",
            Self::Dnf => "sudo dnf install",
        }
        .to_owned();
        for missing in missing {
            let packages = missing.packages();
            command.push(' ');
            command.push_str(match self {
                Self::Apt => packages.apt,
                Self::Dnf => packages.dnf,
            });
        }
        command
    }
}

/// The value of `key` in an `os-release` file, whose lines are `KEY=value`
/// with the value in quotes or without. The two keys read here hold only
/// lower-case names, so nothing in them is escaped.
fn value<'a>(os_release: &'a str, key: &str) -> Option<&'a str> {
    os_release.lines().find_map(|line| {
        let (name, value) = line.trim().split_once('=')?;
        (name == key).then(|| value.trim_matches(['"', '\'']))
    })
}

/// Why Alfonso can't start on this system, in the words for the person and
/// for the program that started it.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct CannotStart {
    event: &'static str,
    code: &'static str,
    message: String,
    /// What installs the missing packages, where that is known.
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
    /// How many things are missing.
    #[serde(skip)]
    count: usize,
}

impl CannotStart {
    /// `program` is the name the person knows it by, `missing` what the
    /// system lacks (never empty), and `os_release` the text of
    /// `/etc/os-release`, if it could be read.
    pub fn missing(program: &str, missing: &[Missing], os_release: Option<&str>) -> Self {
        let command = os_release
            .and_then(Installer::of)
            .map(|installer| installer.command(missing));
        let message = match (&command, missing) {
            (Some(_), [_]) => format!("{program} needs one more package on this computer."),
            (Some(_), _) => format!(
                "{program} needs {} more packages on this computer.",
                missing.len()
            ),
            // The driver isn't one file a person could look for.
            (None, [only @ Missing::VulkanDriver]) => format!(
                "{program} needs {}, which this computer doesn't have.",
                only.name()
            ),
            (None, [only]) => format!(
                "{program} needs a file this computer doesn't have: {}.",
                only.name()
            ),
            (None, _) => format!(
                "{program} needs {} files this computer doesn't have: {}.",
                missing.len(),
                listed(missing)
            ),
        };
        Self {
            event: "cannot_start",
            code: "library_missing",
            message,
            command,
            count: missing.len(),
        }
    }

    /// A Vulkan driver is installed and doesn't work.
    pub fn driver_unusable(program: &str) -> Self {
        Self {
            event: "cannot_start",
            code: "driver_unusable",
            message: format!(
                "The Vulkan graphics driver on this computer doesn't work. Update or \
                 reinstall it from your distribution's packages, then open {program} again."
            ),
            command: None,
            count: 0,
        }
    }

    /// The one line for the program that started this one.
    pub fn line(&self) -> String {
        json(self)
    }

    /// The body of the notice the person gets, the command on a line of its
    /// own.
    pub fn notice(&self) -> String {
        let Some(command) = &self.command else {
            return self.message.clone();
        };
        let them = if self.count == 1 { "it" } else { "them" };
        format!(
            "{} To install {them}, run this in a terminal:\n{command}",
            self.message
        )
    }

    /// The same for the log, in one line.
    pub fn log(&self) -> String {
        match &self.command {
            Some(command) => format!("{} Command: {command}", self.message),
            None => self.message.clone(),
        }
    }
}

/// The one line that says Alfonso can start. Without a `display`, a session
/// to show windows in, the libraries for one couldn't be looked for, and the
/// line says so.
pub fn can_start_line(display: bool) -> String {
    #[derive(Serialize)]
    struct CanStart {
        event: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        display: Option<bool>,
    }
    json(&CanStart {
        event: "can_start",
        display: (!display).then_some(false),
    })
}

fn json(value: &impl Serialize) -> String {
    serde_json::to_string(value).expect("texts and a flag always become JSON")
}

/// "a, b and c".
fn listed(missing: &[Missing]) -> String {
    let names: Vec<_> = missing.iter().map(|missing| missing.name()).collect();
    match names.split_last() {
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
