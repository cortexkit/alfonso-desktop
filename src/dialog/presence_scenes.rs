//! Pictures of answering a paired computer's approvals from this computer: its
//! card before and after set-up, and "Confirm it's you" in each of its states,
//! drawn from a stand-in state with no key store or call. The words are a
//! Mac's.

use alfonso_core::approval_registration::{Busy, ConfirmReason, Failure};
use alfonso_core::panes::approval_key::{self as words, System};
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::presence::PresenceRequest;
use alfonso_core::wire::paired_approval::registration::VouchRefusal;

use crate::panes::computers::approvals_scenes::{off_view, on_view, refused};
use crate::source::approval_key::View;
use crate::source::approval_key::presence_ui::{Phase, Request};
use crate::state::App;

/// The paired computer the approvals scenes' cards wait on.
const TEST_VM: &str = "test-vm-fingerprint";

/// The card from Test VM that needs the person, open, with this computer's
/// state for Test VM as `view` shows it.
fn card(s: &mut App, view: View) {
    crate::approvals_panel::scenes::paired_presence(s);
    // This computer, by the name Test VM's Computers page lists it with.
    s.data
        .computers
        .apply_devices(alfonso_core::wire::computers::DeviceEvent::Snapshot(
            alfonso_core::wire::computers::Inventory {
                fingerprint: Some("a94e3b17c0d258f671ab9e04d3c5620f".into()),
                name: Some("mac-garden".into()),
                devices: Vec::new(),
                unpaired_hub: None,
                local_network_refused: false,
                ..alfonso_core::wire::computers::Inventory::default()
            },
        ));
    let keys = &mut s.data.approval_keys;
    keys.system = System::Mac;
    keys.scene(TEST_VM, view);
}

fn card_not_set_up(s: &mut App) {
    card(s, off_view());
}

fn card_setting_up(s: &mut App) {
    card(
        s,
        View {
            busy: Some(Busy::SettingUp),
            ..off_view()
        },
    );
}

fn card_not_allowed(s: &mut App) {
    card(
        s,
        refused(Failure::Refused(ConfirmReason::VouchRefused(
            VouchRefusal::NotAllowed,
        ))),
    );
}

fn card_unreachable(s: &mut App) {
    card(s, refused(Failure::Unreachable));
}

fn card_cancelled(s: &mut App) {
    card(
        s,
        refused(Failure::Refused(ConfirmReason::ConfirmationRefused)),
    );
}

fn card_set_up(s: &mut App) {
    card(s, on_view(false));
}

/// After Approve: the card's press opened the check, and the card waits.
fn card_waiting(s: &mut App) {
    card(s, on_view(false));
    let request = request(s);
    // The card whose press opened the check: the open card's.
    let pressed = match &*s.windows.get(s.windows.first_id()).dialog {
        Some(crate::dialog::Dialog::Ask(opened)) => Some(opened.id.clone()),
        _ => None,
    };
    let keys = &mut s.data.approval_keys;
    keys.requests.insert(
        (TEST_VM.into(), request.request_id.clone()),
        Request {
            computer: TEST_VM.into(),
            request,
            phase: Phase::Checking { direct: true },
            refusal: None,
            details_open: false,
            offered: true,
            card: pressed,
        },
    );
    keys.changed();
}

/// The sample request: an example of what Test VM asks.
fn request(s: &App) -> PresenceRequest {
    let summary = "Move \u{201c}BAKERYTEST-B\u{201d} to \u{201c}Ada\u{2019}s MacBook Pro\u{201d}?";
    PresenceRequest {
        audience: alfonso_core::wire::paired_approval::presence::Audience::Targeted,
        request_id: "0000000000000000000000000000000c".into(),
        asked_by: "Fonsos and Projects".into(),
        summary: summary.into(),
        summary_sha256: String::new(),
        // A countdown that reads 1:54.
        expires_at_ms: (s.app_clock_ms() + 114_000) as u64,
        pairing: PairingFacts {
            computer: "0101".into(),
            device_fingerprint: "34a31a0d016fad9b86b70ba95f4b21b7".into(),
            pairing_id: "0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:0".into(),
        },
    }
}

/// "Confirm it's you" for Test VM's request, over its card, in `phase`.
fn dialog(s: &mut App, view: View, phase: Phase, refusal: Option<words::Refusal>, details: bool) {
    card(s, view);
    let request = request(s);
    let key = (TEST_VM.to_owned(), request.request_id.clone());
    let now = s.app_clock_ms();
    let keys = &mut s.data.approval_keys;
    *keys.cells.clock = now;
    keys.requests.insert(
        key.clone(),
        Request {
            computer: TEST_VM.into(),
            request,
            phase,
            refusal,
            details_open: details,
            offered: true,
            card: None,
        },
    );
    keys.changed();
    let window = s.windows.first_id();
    crate::dialog::presence::open(s, crate::dialog::one_holder::By::Itself(window), key);
}

fn asked(s: &mut App) {
    dialog(s, on_view(false), Phase::Open, None, false);
}

fn approving(s: &mut App) {
    dialog(
        s,
        on_view(false),
        Phase::Checking { direct: false },
        None,
        false,
    );
}

fn expired(s: &mut App) {
    let until = s.app_clock_ms() + 10_000;
    dialog(
        s,
        on_view(false),
        Phase::Ended {
            words: words::EXPIRED,
            until,
        },
        None,
        false,
    );
}

fn not_accepted(s: &mut App) {
    let refusal = words::Refusal {
        words: "Test VM couldn\u{2019}t check this computer\u{2019}s answer.".into(),
        code: Some("fed_presence_bad_statement".into()),
        waits: false,
    };
    dialog(s, on_view(false), Phase::Open, Some(refusal), true);
}

fn not_sent(s: &mut App) {
    let refusal = words::Refusal {
        words: words::UNSENT.into(),
        code: Some("fed_peer_unreachable".into()),
        waits: false,
    };
    dialog(s, on_view(false), Phase::Open, Some(refusal), false);
}

fn not_set_up(s: &mut App) {
    dialog(s, off_view(), Phase::Open, None, false);
}

/// A decline on its way.
fn declining(s: &mut App) {
    dialog(
        s,
        on_view(false),
        Phase::Sending { decline: true },
        None,
        false,
    );
}

/// Connected Devices asks for a typed
/// confirmation of set-up, and the dialog shows its words beside Confirm
/// and Cancel.
fn typed(s: &mut App) {
    dialog(
        s,
        View {
            devices: Some(alfonso_core::approval_registration::ConnectedDevices::TypedConfirmationNeeded),
            typed: Some(
                "Let Alfonso Desktop on this computer answer approvals from \u{201c}Test VM\u{201d}?"
                    .into(),
            ),
            ..off_view()
        },
        Phase::Open,
        None,
        false,
    );
}

/// What this computer can do on Test VM is being read again.
fn checking(s: &mut App) {
    dialog(
        s,
        View {
            devices: Some(alfonso_core::approval_registration::ConnectedDevices::Unknown),
            ..off_view()
        },
        Phase::Open,
        None,
        false,
    );
}

/// The card while what this computer can do on Test VM is read again.
fn card_checking(s: &mut App) {
    card(
        s,
        View {
            devices: Some(alfonso_core::approval_registration::ConnectedDevices::Unknown),
            ..off_view()
        },
    );
}

fn password(s: &mut App) {
    dialog(s, on_view(true), Phase::Open, None, false);
}

pub(crate) const SCENES: &[crate::Scene] = &[
    ("approval-key-card-not-set-up", card_not_set_up),
    ("approval-key-card-setting-up", card_setting_up),
    ("approval-key-card-not-allowed", card_not_allowed),
    ("approval-key-card-unreachable", card_unreachable),
    ("approval-key-card-cancelled", card_cancelled),
    ("approval-key-card-set-up", card_set_up),
    ("approval-key-card-waiting", card_waiting),
    ("approval-key-card-checking", card_checking),
    ("approval-key-confirm-asked", asked),
    ("approval-key-confirm-approving", approving),
    ("approval-key-confirm-expired", expired),
    ("approval-key-confirm-not-accepted", not_accepted),
    ("approval-key-confirm-not-sent", not_sent),
    ("approval-key-confirm-not-set-up", not_set_up),
    ("approval-key-confirm-password", password),
    ("approval-key-confirm-declining", declining),
    ("approval-key-confirm-typed", typed),
    ("approval-key-confirm-checking", checking),
];
