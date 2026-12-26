//! Pictures of the approvals row on a computer's entry in Computers, in
//! each of its states, drawn from a stand-in state with no key store or
//! call: a paired computer's row, and this computer's own.

use alfonso_core::approval_registration::{
    Busy, ConfirmReason, ConnectedDevices, DeviceFailure, Failure, LocalNote, LocalState,
    Permission, Vault,
};
use alfonso_core::panes::approval_key::{KeyState, Remote, System};
use alfonso_core::wire::paired_approval::registration::VouchRefusal;

use super::scenes::{Storyboard, storyboard};
use crate::source::approval_key::{HereView, View};
use crate::state::App;

/// Pairing id of the sample paired computer, Test VM.
const TEST_VM: &str = "51c309aa7e42d1b86f03c4d72a90e6f5";

pub(crate) fn off_view() -> View {
    View {
        key: KeyState::Missing,
        app: None,
        remote: Remote::None,
        devices: Some(ConnectedDevices::NotRegistered),
        vault: None,
        busy: None,
        setup_failure: None,
        turn_off_failure: None,
        typed: None,
        typed_expired: false,
        permission: Some(Permission::Off),
        permission_note: None,
        again_typed: None,
    }
}

pub(crate) fn on_view(password_only: bool) -> View {
    View {
        key: KeyState::Found { password_only },
        remote: Remote::Registered { ours: true },
        devices: Some(ConnectedDevices::Registered),
        vault: Some(Vault::Ready),
        permission: Some(Permission::Eligible),
        ..off_view()
    }
}

pub(crate) fn refused(reason: Failure<ConfirmReason>) -> View {
    View {
        devices: Some(ConnectedDevices::Failed(DeviceFailure::Confirm(reason))),
        ..off_view()
    }
}

fn show(s: &mut App, system: System, view: View) {
    storyboard(s, Storyboard::Opened);
    let keys = &mut s.data.approval_keys;
    keys.system = system;
    keys.scene(TEST_VM, view);
}

fn off(s: &mut App) {
    show(s, System::Mac, off_view());
}

fn on(s: &mut App) {
    show(s, System::Mac, on_view(false));
}

fn password(s: &mut App) {
    show(s, System::Mac, on_view(true));
}

fn again(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            remote: Remote::Registered { ours: false },
            permission: Some(Permission::RegisteredElsewhere),
            ..off_view()
        },
    );
}

fn setting_up(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            busy: Some(Busy::SettingUp),
            ..off_view()
        },
    );
}

fn not_allowed(s: &mut App) {
    show(
        s,
        System::Mac,
        refused(Failure::Refused(ConfirmReason::VouchRefused(
            VouchRefusal::NotAllowed,
        ))),
    );
}

/// Beyond the reference pictures: Connected Devices asks for a typed
/// confirmation of set-up, in its own words.
fn typed(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            devices: Some(ConnectedDevices::TypedConfirmationNeeded),
            typed: Some(
                "Let Alfonso Desktop on this computer answer approvals from \u{201c}Test VM\u{201d}?"
                    .into(),
            ),
            ..off_view()
        },
    );
}

/// Beyond the reference pictures: the typed confirmation ran out.
fn typed_expired(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            typed_expired: true,
            ..off_view()
        },
    );
}

/// Beyond the reference pictures: Turn off couldn't reach Test VM.
fn turn_off_failed(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            turn_off_failure: Some(Failure::Unreachable),
            ..on_view(false)
        },
    );
}

/// The row while what this computer can do on Test VM is read again, as
/// after a Turn off whose answer was lost.
fn checking(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            devices: Some(ConnectedDevices::Unknown),
            ..on_view(false)
        },
    );
}

/// The same row on Windows and on Linux, which never use a Mac's words.
fn on_windows(s: &mut App) {
    show(s, System::Windows, on_view(false));
}

fn password_linux(s: &mut App) {
    show(s, System::Linux, on_view(true));
}

fn again_windows(s: &mut App) {
    show(
        s,
        System::Windows,
        View {
            remote: Remote::Registered { ours: false },
            permission: Some(Permission::RegisteredElsewhere),
            ..off_view()
        },
    );
}

/// This computer's own row, before it is set up.
fn permissions_here(s: &mut App) {
    storyboard(s, Storyboard::ThisComputer);
    let keys = &mut s.data.approval_keys;
    keys.system = System::Mac;
    keys.scene_here(HereView {
        key: KeyState::Missing,
        state: LocalState::Off,
        note: None,
        typed: None,
        registered: false,
        vault: false,
    });
}

/// This computer's own row, with a registered key that its key store no longer
/// has.
fn key_gone_here(s: &mut App) {
    permissions_here(s);
    let keys = &mut s.data.approval_keys;
    keys.scene_here(HereView {
        key: KeyState::Missing,
        state: LocalState::KeyGone,
        note: None,
        typed: None,
        registered: false,
        vault: false,
    });
}

/// This computer has no key store, so the Credential Vault keeps its key.
fn vault_here(s: &mut App, state: LocalState, note: Option<LocalNote>) {
    storyboard(s, Storyboard::ThisComputer);
    let keys = &mut s.data.approval_keys;
    keys.system = System::Linux;
    keys.scene_here(HereView {
        key: KeyState::NoStore,
        state,
        note,
        typed: None,
        registered: state == LocalState::On,
        vault: true,
    });
}

fn vault_off(s: &mut App) {
    vault_here(s, LocalState::Off, None);
}

fn vault_on(s: &mut App) {
    vault_here(s, LocalState::On, None);
}

fn vault_another(s: &mut App) {
    vault_here(s, LocalState::DifferentKey, Some(LocalNote::AnotherSince));
}

fn vault_not_served(s: &mut App) {
    vault_here(s, LocalState::NotServed, None);
}

/// A paired computer's row on a computer without a key store.
fn vault_paired(s: &mut App) {
    show(
        s,
        System::Linux,
        View {
            key: KeyState::NoStore,
            ..off_view()
        },
    );
}

fn permissions_off(s: &mut App) {
    show(s, System::Mac, off_view());
}

/// On for other approvals, but the computer that vouched for this one can no
/// longer confirm desktops, so permission approvals there need Set up
/// again.
fn lost_view() -> View {
    View {
        permission: Some(Permission::Lost),
        ..on_view(false)
    }
}

fn permissions_paired(s: &mut App) {
    show(s, System::Mac, lost_view());
}

fn permissions_ready(s: &mut App) {
    show(s, System::Mac, on_view(false));
}

/// Set-up's confirmation got no answer, and the read after it didn't say
/// what it left.
fn permissions_pending(s: &mut App) {
    show(
        s,
        System::Mac,
        View {
            devices: Some(ConnectedDevices::ConfirmOutcomeUnknown),
            permission: Some(Permission::SetupUnconfirmed),
            ..off_view()
        },
    );
}

fn permissions_password(s: &mut App) {
    show(s, System::Mac, on_view(true));
}

/// The row with both its controls, under long names for both computers.
fn permissions_long(s: &mut App) {
    const OTHER: &str = "Pocket terminal with an exceptionally long inventory name and a second equally long descriptive name";
    permissions_paired(s);
    let computers = &mut s.data.computers;
    if let Some(Ok(list)) = &mut computers.read {
        for item in &mut list.devices {
            item.name = OTHER.into();
        }
    }
    if let Some(inventory) = &mut computers.inventory {
        inventory.name = Some(
            "Workstation with an exceptionally long inventory name and a second equally long descriptive name"
                .into(),
        );
        for item in &mut inventory.devices {
            item.name = Some(OTHER.into());
        }
    }
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-permissions-here", permissions_here),
    ("computers-key-gone-here", key_gone_here),
    ("computers-permissions-off", permissions_off),
    ("computers-vault-key-off", vault_off),
    ("computers-vault-key-on", vault_on),
    ("computers-vault-key-another", vault_another),
    ("computers-vault-key-not-served", vault_not_served),
    ("computers-vault-key-paired", vault_paired),
    ("computers-permissions-paired", permissions_paired),
    ("computers-permissions-ready", permissions_ready),
    ("computers-permissions-pending", permissions_pending),
    ("computers-permissions-password", permissions_password),
    ("computers-permissions-long", permissions_long),
    ("computers-approvals-off", off),
    ("computers-approvals-on", on),
    ("computers-approvals-password", password),
    ("computers-approvals-again", again),
    ("computers-approvals-setting-up", setting_up),
    ("computers-approvals-not-allowed", not_allowed),
    ("computers-approvals-typed", typed),
    ("computers-approvals-typed-expired", typed_expired),
    ("computers-approvals-turn-off-failed", turn_off_failed),
    ("computers-approvals-checking", checking),
    ("computers-approvals-on-windows", on_windows),
    ("computers-approvals-password-linux", password_linux),
    ("computers-approvals-again-windows", again_windows),
];
