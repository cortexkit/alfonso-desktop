use super::*;

const DEBIAN_12: &str = r#"PRETTY_NAME="Debian GNU/Linux 12 (bookworm)"
NAME="Debian GNU/Linux"
VERSION_ID="12"
VERSION="12 (bookworm)"
VERSION_CODENAME=bookworm
ID=debian
"#;
const UBUNTU_24_04: &str = r#"PRETTY_NAME="Ubuntu 24.04.1 LTS"
NAME="Ubuntu"
VERSION_ID="24.04"
ID=ubuntu
ID_LIKE=debian
UBUNTU_CODENAME=noble
"#;
const ROCKY_9: &str = r#"NAME="Rocky Linux"
VERSION="9.5 (Blue Onyx)"
ID="rocky"
ID_LIKE="rhel centos fedora"
VERSION_ID="9.5"
PLATFORM_ID="platform:el9"
"#;
const FEDORA: &str = r#"NAME="Fedora Linux"
VERSION="45 (Workstation Edition)"
ID=fedora
VERSION_ID=45
PLATFORM_ID="platform:f45"
"#;
const ARCH: &str = r#"NAME="Arch Linux"
PRETTY_NAME="Arch Linux"
ID=arch
BUILD_ID=rolling
"#;

const KEYBOARD: Missing = Missing::Library(&XKBCOMMON_X11);
const BOTH: &[Missing] = &[KEYBOARD, Missing::VulkanDriver];

fn said(missing: &[Missing], os_release: Option<&str>) -> (String, Option<String>) {
    let said = CannotStart::missing("Alfonso", missing, os_release);
    (said.message, said.command)
}

#[test]
fn one_missing_package_is_counted_and_its_command_fits_the_system() {
    for (system, command) in [
        (DEBIAN_12, "sudo apt install libxkbcommon-x11-0"),
        (UBUNTU_24_04, "sudo apt install libxkbcommon-x11-0"),
        (ROCKY_9, "sudo dnf install libxkbcommon-x11"),
        (FEDORA, "sudo dnf install libxkbcommon-x11"),
    ] {
        assert_eq!(
            said(&[KEYBOARD], Some(system)),
            (
                "Alfonso needs one more package on this computer.".into(),
                Some(command.into())
            )
        );
    }
}

#[test]
fn two_missing_packages_go_into_one_command() {
    for (system, command) in [
        (
            DEBIAN_12,
            "sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers",
        ),
        (
            UBUNTU_24_04,
            "sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers",
        ),
        (
            ROCKY_9,
            "sudo dnf install libxkbcommon-x11 mesa-vulkan-drivers",
        ),
        (
            FEDORA,
            "sudo dnf install libxkbcommon-x11 mesa-vulkan-drivers",
        ),
    ] {
        assert_eq!(
            said(BOTH, Some(system)),
            (
                "Alfonso needs 2 more packages on this computer.".into(),
                Some(command.into())
            )
        );
    }
}

/// Linux Mint and the like name the system they are made from only in
/// `ID_LIKE`, in single quotes, double quotes or none.
#[test]
fn a_relative_takes_the_command_of_the_system_it_is_made_from() {
    for (system, starts) in [
        ("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n", "sudo apt "),
        ("ID=nobara\nID_LIKE='rhel centos fedora'\n", "sudo dnf "),
        ("ID_LIKE=fedora\nID=\"rhel\"\n", "sudo dnf "),
    ] {
        let (_, command) = said(&[KEYBOARD], Some(system));
        assert!(command.unwrap().starts_with(starts), "{system}");
    }
}

#[test]
fn elsewhere_the_missing_files_are_named_and_no_command_is_given() {
    let suse = "ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n";
    // The version's name isn't the system's.
    let misleading = "NAME=debian\nVARIANT_ID=ubuntu\nID=other\n";
    for system in [Some(ARCH), Some(suse), Some(misleading), Some(""), None] {
        assert_eq!(
            said(&[KEYBOARD], system),
            (
                "Alfonso needs a file this computer doesn't have: libxkbcommon-x11.so.0.".into(),
                None
            )
        );
        assert_eq!(
            said(BOTH, system),
            (
                "Alfonso needs 2 files this computer doesn't have: libxkbcommon-x11.so.0 and \
                 a Vulkan graphics driver."
                    .into(),
                None
            )
        );
    }
    assert_eq!(
        said(&[Missing::VulkanDriver], None).0,
        "Alfonso needs a Vulkan graphics driver, which this computer doesn't have."
    );
    assert_eq!(
        said(
            &[Missing::Library(&XINPUT), KEYBOARD, Missing::VulkanDriver],
            None
        )
        .0,
        "Alfonso needs 3 files this computer doesn't have: libXi.so.6, \
         libxkbcommon-x11.so.0 and a Vulkan graphics driver."
    );
}

/// `ck` reads these lines, so their form is fixed to the letter.
#[test]
fn the_lines_for_the_program_that_started_alfonso() {
    let said = CannotStart::missing("Alfonso", BOTH, Some(DEBIAN_12));
    assert_eq!(
        said.line(),
        r#"{"event":"cannot_start","code":"library_missing","message":"Alfonso needs 2 more packages on this computer.","command":"sudo apt install libxkbcommon-x11-0 mesa-vulkan-drivers"}"#
    );
    let said = CannotStart::missing("Alfonso", &[KEYBOARD], None);
    assert_eq!(
        said.line(),
        r#"{"event":"cannot_start","code":"library_missing","message":"Alfonso needs a file this computer doesn't have: libxkbcommon-x11.so.0."}"#
    );
    assert_eq!(
        CannotStart::driver_unusable("Alfonso").line(),
        r#"{"event":"cannot_start","code":"driver_unusable","message":"The Vulkan graphics driver on this computer doesn't work. Update or reinstall it from your distribution's packages, then open Alfonso again."}"#
    );
    assert_eq!(can_start_line(true), r#"{"event":"can_start"}"#);
    assert_eq!(
        can_start_line(false),
        r#"{"event":"can_start","display":false}"#
    );
}

#[test]
fn the_notice_gives_the_command_a_line_of_its_own() {
    let one = CannotStart::missing("Alfonso", &[KEYBOARD], Some(DEBIAN_12));
    assert_eq!(
        one.notice(),
        "Alfonso needs one more package on this computer. To install it, run this in a \
         terminal:\nsudo apt install libxkbcommon-x11-0"
    );
    let two = CannotStart::missing("Alfonso Setup", BOTH, Some(ROCKY_9));
    assert_eq!(
        two.notice(),
        "Alfonso Setup needs 2 more packages on this computer. To install them, run this in \
         a terminal:\nsudo dnf install libxkbcommon-x11 mesa-vulkan-drivers"
    );
    assert_eq!(
        two.log(),
        "Alfonso Setup needs 2 more packages on this computer. Command: sudo dnf install \
         libxkbcommon-x11 mesa-vulkan-drivers"
    );
    let unnamed = CannotStart::missing("Alfonso", &[KEYBOARD], Some(ARCH));
    assert_eq!(unnamed.notice(), unnamed.message);
    assert_eq!(unnamed.log(), unnamed.message);
}

#[test]
fn the_window_system_is_the_one_winit_takes() {
    let session = |set: &[(&str, &str)]| {
        let set: Vec<_> = set
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        WindowSystem::of_session(|name| {
            set.iter()
                .find(|(set, _)| set == name)
                .map(|(_, value)| value.clone())
        })
    };
    use WindowSystem::{Wayland, X11};
    assert_eq!(session(&[("DISPLAY", ":0")]), Some(X11));
    // A Wayland session offers X11 as well.
    assert_eq!(
        session(&[("DISPLAY", ":0"), ("WAYLAND_DISPLAY", "wayland-0")]),
        Some(Wayland)
    );
    assert_eq!(session(&[("WAYLAND_SOCKET", "7")]), Some(Wayland));
    assert_eq!(
        session(&[("WAYLAND_DISPLAY", ""), ("WAYLAND_SOCKET", "7")]),
        Some(Wayland)
    );
    assert_eq!(
        session(&[("WAYLAND_DISPLAY", ""), ("DISPLAY", ":0")]),
        Some(X11)
    );
    assert_eq!(session(&[("DISPLAY", "")]), None);
    assert_eq!(session(&[]), None);
}

#[test]
fn only_a_driver_that_isnt_there_counts_as_missing() {
    // Rune's own words, from `linux_vulkan_direct/manifests.rs` and
    // `instance.rs` at the pinned commit.
    for error in [
        "loader-free Vulkan: no root-owned driver manifest in /usr/share/vulkan/icd.d or /etc/vulkan/icd.d (writable paths are not trusted)",
        "loader-free Vulkan: no applicable manifest with a trusted system ICD library: /usr/share/vulkan/icd.d/nvidia_icd.json: no trusted system library for libGLX_nvidia.so.0",
    ] {
        assert_eq!(DriverTrouble::of_error(error), DriverTrouble::NotInstalled);
    }
    for error in [
        "loader-free Vulkan: no system ICD with usable X11 window surfaces and adapters: /usr/lib/libvulkan_radeon.so: no usable Vulkan adapter",
        "something new",
    ] {
        assert_eq!(DriverTrouble::of_error(error), DriverTrouble::Unusable);
    }
}
