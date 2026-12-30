//! Pictures of the approvals row on a computer's entry in Computers, in
//! each of its states, drawn from a stand-in state with no key store or
//! call: a paired computer's row, and this computer's own.

use std::collections::BTreeMap;

use alfonso_core::approval_registration::{
    Busy, ConfirmReason, ConnectedDevices, DeviceFailure, Failure, LocalNote, LocalState,
    Permission, Vault,
};
use alfonso_core::panes::approval_key::{KeyState, Remote, System};
use alfonso_core::setting_renewal::{Note, sample};
use alfonso_core::wire::approvers::ApproverList;
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::paired_approval::registration::VouchRefusal;
use alfonso_core::wire::settings::{Schema, decode_schema};
use serde_json::{Value, json};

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

/// This computer's own entry with its key registered.
pub(super) fn new_key(s: &mut App) {
    permissions_here(s);
    s.data.approval_keys.scene_here(HereView {
        key: KeyState::Found {
            password_only: false,
        },
        state: LocalState::On,
        note: None,
        typed: None,
        registered: true,
        vault: false,
    });
}

pub(super) const OWN_KEY: &str = "d4d5a15e3311097ca196aac44f08fd16fc8bb621aae34e95c45d3f81647784c6";

pub(super) fn own_sample(status: &str, revision: &str, other_devices: bool) -> ApproverList {
    let recorded: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/approver-list-v1/two-devices.json"
    )))
    .expect("the recorded device list");
    let mut list: ApproverList = serde_json::from_value(recorded["response"].clone())
        .expect("the recorded device list reply");
    if !other_devices {
        list.keys.retain(|row| row.this_computer);
    }
    list.keys
        .iter_mut()
        .find(|row| row.id == OWN_KEY)
        .unwrap()
        .state = status.into();
    list.revision = revision.into();
    list
}

pub(super) fn own_example(s: &mut App, status: &str, revision: &str, other_devices: bool) {
    if !s.sample() {
        return;
    }
    new_key(s);
    if let Some(inventory) = &mut s.data.computers.inventory {
        inventory.name = Some("Studio".into());
    }
    s.data.approval_keys.scene_own_approver(OWN_KEY);
    let list = &mut s.data.approvers;
    list.offer(Some(1));
    let serial = list.reading();
    list.read(1, serial, Ok(own_sample(status, revision, other_devices)));
}

fn own_on(s: &mut App) {
    own_example(s, "taken", "1", false);
}

fn own_waiting(s: &mut App) {
    own_example(s, "waiting", "1", false);
}

fn own_removed(s: &mut App) {
    own_example(s, "removed", "1", false);
}

/// The shared settings a replaced key signed, `values`, those at `unticked`
/// taken out, in the dialog over Computers.
fn confirm_settings(
    s: &mut App,
    values: Vec<(&'static str, String, Value)>,
    unticked: &[usize],
    note: Option<Note>,
) {
    if !s.sample() {
        return;
    }
    new_key(s);
    s.data.apply_module_names(service_names());
    let window = s.windows.first_id();
    let schemas: BTreeMap<String, Schema> = MADE_UP
        .into_iter()
        .filter_map(|(module, title)| Some((module.to_owned(), made_up(module, title)?)))
        .collect();
    let step = sample::step(values, unticked, note, &|module, place, value| {
        crate::dialog::shared_settings::has_words(s, module, place, value, schemas.get(module))
    });
    let waiting = step.round().map_or(0, |round| round.waiting());
    let keys = &mut s.data.approval_keys;
    let serial = keys.scene_renewal(waiting, Some((window, step)), schemas);
    crate::dialog::shared_settings::open(s, window, serial);
}

/// The names CortexKit gives the services in these pictures.
fn service_names() -> ModuleNames {
    let modules = [
        ("astrocyte", "Spending Tracker"),
        ("aft", "Agent Foundational Toolkit"),
        ("magic-context", "Context and Memory Manager"),
    ]
    .map(
        |(id, name)| json!({"module_id": id, "display_name": name, "roles": [], "control_ops": []}),
    );
    let catalog = serde_json::from_value(json!({"generation": 1, "modules": modules}));
    ModuleNames::from_catalog(&catalog.expect("a list of services"))
}

/// Services with settings of this picture alone, by what each is titled.
const MADE_UP: [(&str, &str); 2] = [
    ("aft", "Sample setting"),
    (
        "magic-context",
        "A setting whose title is so long that it takes a second line in the dialog, and still \
         doesn\u{2019}t push anything out",
    ),
];

fn made_up(module: &str, title: &str) -> Option<Schema> {
    let settings: serde_json::Map<String, Value> = (1..=70)
        .map(|at| {
            let setting = json!({"type": "integer", "title": format!("{title} {at}")});
            (format!("setting-{at:02}"), setting)
        })
        .collect();
    let reply = json!({
        "module_id": module, "schema_digest": "", "schema": {"properties": settings}
    });
    decode_schema(&serde_json::to_vec(&reply).ok()?).ok()
}

fn budget(place: &str, value: Value) -> (&'static str, String, Value) {
    ("astrocyte", format!("/spend_limits/{place}"), value)
}

fn shared_settings(s: &mut App) {
    let values = vec![
        budget("overall/month_usd", json!(200)),
        budget("alfonso_default/day_usd", json!(10)),
        budget("at_limit", json!("card")),
    ];
    confirm_settings(s, values, &[2], None);
}

fn shared_settings_row(s: &mut App) {
    if s.sample() {
        new_key(s);
        let keys = &mut s.data.approval_keys;
        keys.scene_renewal(2, None, Default::default());
    }
}

fn shared_settings_many(s: &mut App) {
    let values = (1..=70).map(|at| ("aft", format!("/setting-{at:02}"), json!(at * 10)));
    confirm_settings(s, values.collect(), &[], None);
}

/// Long titles and values, a setting this app doesn't know, a budget for
/// projects, Windows' line and what came of an earlier press.
fn shared_settings_long(s: &mut App) {
    let values = vec![
        ("magic-context", "/setting-01".into(), json!(12)),
        ("magic-context", "/unheard-of".into(), json!("x")),
        budget(
            "project",
            json!({"one": {"month_usd": 1200.5}, "two": {"day_usd": 3, "month_usd": 40}}),
        ),
    ];
    confirm_settings(s, values, &[0], Some(Note::Left(2)));
    s.data.approval_keys.system = System::Windows;
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("computers-shared-settings", shared_settings),
    ("computers-shared-settings-row", shared_settings_row),
    ("computers-shared-settings-many", shared_settings_many),
    ("computers-shared-settings-long", shared_settings_long),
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
    ("computers-own-approvals-on", own_on),
    ("computers-own-approvals-waiting", own_waiting),
    ("computers-own-approvals-removed", own_removed),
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
