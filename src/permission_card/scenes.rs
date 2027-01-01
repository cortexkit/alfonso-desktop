//! Named scenes of the card alone, for pictures: the main window draws the
//! card instead of the app. Draw each at the size of its guide.

use std::cell::Cell;
use std::path::PathBuf;

use alfonso_core::wire::permission_setup::{Handoff, VerifiedFile};
use subc_client_rs::{
    PermissionSetupFeature as Feature, PermissionSetupFileIdentity, PermissionSetupInstallId,
    PermissionSetupPermission as Permission, PermissionSetupProgram as Program,
    PermissionSetupResolveReply,
};

use super::Card;
use crate::Scene;
use crate::state::App;
use crate::state::window::MAIN;

pub(crate) const SCENES: &[Scene] = &[
    ("permission-card-mail-folders", |s| {
        show_mac(s, Feature::Mail, Permission::FullDiskAccess, false, (27, 3))
    }),
    ("permission-card-messages-folders", |s| {
        show_mac(
            s,
            Feature::Messages,
            Permission::FullDiskAccess,
            false,
            (27, 3),
        );
    }),
    ("permission-card-monitoring", |s| {
        show_mac(
            s,
            Feature::ComputerUse,
            Permission::InputMonitoring,
            false,
            (27, 3),
        )
    }),
    ("permission-card-control-273", |s| {
        show_mac(
            s,
            Feature::ComputerUse,
            Permission::Accessibility,
            false,
            (27, 3),
        )
    }),
    ("permission-card-computer-use", |s| {
        show(s, Feature::ComputerUse, Permission::Accessibility, false)
    }),
    ("permission-card-screen-recording", |s| {
        show_mac(
            s,
            Feature::ComputerUse,
            Permission::ScreenRecording,
            false,
            (27, 3),
        );
        if let Some(card) = s.permission_card.card.as_mut() {
            card.guide = super::rules::Guide::Listed;
        }
    }),
    ("permission-card-mail", |s| {
        show(s, Feature::Mail, Permission::FullDiskAccess, false)
    }),
    ("permission-card-calendar", |s| {
        show(s, Feature::Calendar, Permission::Calendars, false)
    }),
    // The longest line of the features that take no file.
    ("permission-card-reminders", |s| {
        show(s, Feature::Reminders, Permission::Reminders, false)
    }),
    ("permission-card-changed", |s| {
        show(s, Feature::ComputerUse, Permission::Accessibility, true)
    }),
];

fn show(s: &mut App, feature: Feature, permission: Permission, changed: bool) {
    show_mac(s, feature, permission, changed, (27, 2));
}

fn show_mac(
    s: &mut App,
    feature: Feature,
    permission: Permission,
    changed: bool,
    version: (i64, i64),
) {
    let program = match permission {
        Permission::Calendars | Permission::Reminders | Permission::Contacts => {
            Program::CerebellumPim
        }
        Permission::FullDiskAccess => Program::CerebellumFda,
        _ => Program::Cerebellum,
    };
    // The reply names a Mac file even when Windows draws the scene.
    // Path::join would put a backslash before the program on Windows.
    let folder = match program {
        _ if version < (27, 3) => "/sample",
        Program::CerebellumFda => "/sample/Mail and Messages for Fonsos.app/Contents/MacOS",
        _ => "/sample/Browser and Computer Use.app/Contents/MacOS",
    };
    let reply = PermissionSetupResolveReply::new(
        PermissionSetupInstallId::new("sample").expect("a plain id"),
        program,
        PathBuf::from(format!("{folder}/{}", program.as_str())),
        "0".repeat(64),
        PermissionSetupFileIdentity {
            device: 0,
            inode: 0,
            mtime_sec: 0,
            mtime_nsec: 0,
            ctime_sec: 0,
            ctime_nsec: 0,
        },
    )
    .expect("a well-formed reply");
    s.permission_card.card = Some(Card {
        key: MAIN.into(),
        guide: super::rules::Guide::for_row(feature, permission, version),
        handoff: Handoff {
            feature,
            permission,
            program,
            file: VerifiedFile::of(&reply),
        },
        icon: icon(),
        drag_icon: None,
        #[cfg(target_os = "macos")]
        carrier_picture: None,
        #[cfg(target_os = "macos")]
        carrier: None,
        changed,
        window: None,
        dragged: Cell::new(false),
        refused: Cell::new(false),
    });
}

/// The icon macOS gives every plain program, read from one it always has.
#[cfg(target_os = "macos")]
fn icon() -> Option<rune::Pixels> {
    let side = super::ICON_PIXELS;
    let rgba = super::mac::icon(std::path::Path::new("/bin/ls"), side)?;
    Some(rune::Pixels::from_rgba(side, side, rgba))
}

#[cfg(not(target_os = "macos"))]
fn icon() -> Option<rune::Pixels> {
    None
}
