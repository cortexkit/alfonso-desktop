use std::time::Duration;

use crate::gate::{Operation, Press};
use crate::wire::Op;
use crate::wire::computers::{Computers, Device, Share};
use crate::wire::remote_pairing::{Class, RemotePairing, Write, WriteStatus};

use super::remote::{Action, Adding, class_word};
use super::{allowed, details};

/// How long an armed control waits for a second press.
pub const ARMED_FOR: Duration = Duration::from_secs(5);
/// The same for Unpair on the person's main computer, whose row then says
/// what that costs: long enough to read it.
const ARMED_WITH_WORDS: Duration = Duration::from_secs(15);

/// How long Unpair on the computer `fingerprint` waits for its second press.
pub fn unpair_armed_for(held: &Computers, fingerprint: &str) -> Duration {
    if super::hub::is_main(held, fingerprint) {
        ARMED_WITH_WORDS
    } else {
        ARMED_FOR
    }
}

/// How long a control that widens a device's access must be held.
pub const HOLD: Duration = crate::hold::DURATION;

/// Words shown while the daemon may be waiting on its system prompt.
pub const SYSTEM_PROMPT: &str = "Verify it\u{2019}s you if this computer asks.";

/// The change addressed by a key in the Computers place.
pub enum ActionKey {
    /// Open the chooser for the picked computer.
    Add,
    /// Pick the chooser's highlighted device.
    Pick,
    /// Act on the device chooser or the attempt it started.
    Attempt(Action),
    /// Allow the picked phone to use the vault.
    Vault,
    /// Change the switch in this zero-based position of the picked computer.
    Switch(usize),
}

pub(super) const ADD_KEY: &str = "a";

/// A computer action by its pane key. The caller supplies an add panel only
/// while it is visible; device keys are independent of the computer rows.
pub fn action_key(
    key: &str,
    computer_open: bool,
    adding: Option<&Adding>,
    state: &RemotePairing,
) -> Option<ActionKey> {
    let picking = adding.is_some_and(Adding::picking);
    let open = adding.is_some_and(|adding| adding.open(state));
    if computer_open && key == ADD_KEY {
        return Some(ActionKey::Add);
    }
    Some(match key {
        "enter" if picking => ActionKey::Pick,
        "enter" if adding.is_some() => ActionKey::Attempt(Action::Done),
        "escape" if picking => ActionKey::Attempt(Action::Cancel),
        "r" if adding.is_some() => ActionKey::Attempt(Action::Check),
        "m" if open => ActionKey::Attempt(Action::Match),
        "n" if open => ActionKey::Attempt(Action::Mismatch),
        "c" if open => ActionKey::Attempt(Action::Cancel),
        "v" => ActionKey::Vault,
        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" if computer_open => {
            ActionKey::Switch(usize::from(key.as_bytes()[0] - b'1'))
        }
        _ => return None,
    })
}

/// What a press of Unpair may do.
pub enum UnpairPress {
    /// The input did not count as a press.
    Ignore,
    /// Ask for another press on this computer's Unpair control.
    Arm,
    /// Ask the input gate to authorize unpairing this computer.
    Send(Operation),
}

/// A first press only arms Unpair; a second on the same computer may send.
pub fn unpair_press(fingerprint: &str, armed: Option<&str>, press: Press) -> UnpairPress {
    if press == Press::Refused {
        UnpairPress::Ignore
    } else if armed == Some(fingerprint) {
        UnpairPress::Send(Operation {
            kind: "callosum.unpair",
            target: fingerprint.into(),
            choice: "unpair".into(),
        })
    } else {
        UnpairPress::Arm
    }
}

/// The words on Unpair while a press is armed or a request is on its way.
pub fn unpair_label(resting: &str, armed: bool, busy: bool) -> &str {
    if busy {
        "Unpairing…"
    } else if armed {
        "Press again to unpair"
    } else {
        resting
    }
}

/// Changes going on or last refused for one computer's card.
pub struct ComputerChanges<'a> {
    /// An unpair has not received an answer yet.
    pub unpairing: bool,
    /// Another device's unpair hasn't: this one can go once it has.
    pub unpair_waits: bool,
    /// Why an unpair did not finish.
    pub unpair_failure: Option<&'a str>,
    /// The module and share whose switch is changing.
    pub sharing: Option<(&'a str, &'a str)>,
    /// Why a change to one of the computer's sharing switches did not finish.
    pub sharing_failure: Option<&'a str>,
}

/// Shows each pending or failed change only on the computer it belongs to.
pub fn computer_changes<'a>(state: &'a Computers, fingerprint: &str) -> ComputerChanges<'a> {
    let failure = |entry: &'a Option<(String, String)>| {
        entry
            .as_ref()
            .filter(|(f, _)| f == fingerprint)
            .map(|(_, reason)| reason.as_str())
    };
    let unpairing = super::unpair::under_way(state, fingerprint);
    ComputerChanges {
        unpairing,
        unpair_waits: !unpairing && state.unpair_under_way(),
        // A computer can also have been ticked in the question about another
        // one.
        unpair_failure: failure(&state.failed)
            .or_else(|| super::unpair::device_failure(state, fingerprint)),
        sharing: state
            .sharing
            .as_ref()
            .filter(|(f, ..)| f == fingerprint)
            .map(|(_, m, s)| (m.as_str(), s.as_str())),
        sharing_failure: failure(&state.sharing_failed),
    }
}

/// The change the sharing switch asks the input gate to authorize.
pub fn share_operation(fingerprint: &str, share: &Share, enable: bool) -> Operation {
    Operation {
        kind: "callosum.sharing_set",
        target: format!("{fingerprint}/{}/{}", share.module, share.share),
        choice: if enable { "on" } else { "off" }.into(),
    }
}

/// The change named by a digit on the picked computer.
pub enum SwitchPick<'a> {
    /// One of the computer's sharing switches, in the order shown.
    Share(&'a Share),
    /// Permission to add a phone or app after the sharing switches.
    Permission {
        /// The computer whose permission set would change, if read yet.
        device: Option<&'a Device>,
        /// The kind of device whose permission would change.
        class: Class,
    },
    /// Permission to add computers, after those two, where the service has it.
    Computers,
}

/// Resolves a zero-based digit position in the switches on a paired computer.
/// Keyboard changes to sharing wait for any existing sharing change to finish.
pub fn switch_pick<'a>(
    state: &'a Computers,
    fingerprint: &str,
    index: usize,
) -> Option<SwitchPick<'a>> {
    let device = details(state.inventory.as_ref(), fingerprint);
    let shares = device.and_then(|d| d.shares.as_deref()).unwrap_or_default();
    let class = match index.checked_sub(shares.len()) {
        Some(2) => {
            return super::introductions::adds_computers(state, fingerprint)
                .then_some(SwitchPick::Computers);
        }
        Some(0) => Some(Class::Phone),
        Some(1) => Some(Class::App),
        _ => None,
    };
    if let Some(class) = class {
        Some(SwitchPick::Permission { device, class })
    } else {
        shares
            .get(index)
            .filter(|_| state.sharing.is_none())
            .map(SwitchPick::Share)
    }
}

/// A remote device change and, if it widens access, the control to hold.
pub struct AccessChange {
    /// The exact change to authorize before the request goes out.
    pub operation: Operation,
    /// The request that may be sent once the input gate permits it.
    pub write: Write,
    /// The hold to complete first, or none when narrowing access.
    pub hold: Option<AccessHold>,
}

/// The control that must be held to widen a device's access.
pub struct AccessHold {
    /// Names the control so only it shows this hold's progress.
    pub key: String,
    /// The length the control must be held.
    pub length: Duration,
    /// Why the control is held, for the record of a hold that could not finish.
    pub what: &'static str,
}

/// Turns one class of permission on or off, leaving the other as it is.
pub fn permission_change(
    state: &RemotePairing,
    fingerprint: &str,
    device: Option<&Device>,
    class: Class,
) -> Option<AccessChange> {
    if state.sending(Op::CallosumRemotePairingPermissionSet) {
        return None;
    }
    let (phone, app) = allowed(device);
    let on = match class {
        Class::Phone => phone,
        Class::App => app,
    };
    let (phone, app) = match class {
        Class::Phone => (!on, app),
        Class::App => (phone, !on),
    };
    Some(AccessChange {
        operation: Operation {
            kind: "callosum.remote_pairing_permission_set",
            target: format!("{fingerprint}/{}", class_word(class)),
            choice: if on { "off" } else { "on" }.into(),
        },
        write: Write::PermissionSet {
            fingerprint: fingerprint.into(),
            phone,
            app,
            computer: None,
        },
        hold: (!on).then(|| AccessHold {
            key: permission_key(fingerprint, class),
            length: HOLD,
            what: "let a computer add devices here",
        }),
    })
}

/// The request and hold needed to let a remotely added phone use the vault.
pub fn vault_change(state: &RemotePairing, fingerprint: &str) -> Option<AccessChange> {
    (!state.sending(Op::CallosumVaultHoldClear)).then(|| AccessChange {
        operation: Operation {
            kind: "callosum.vault_hold_clear",
            target: fingerprint.into(),
            choice: "allow".into(),
        },
        write: Write::VaultHoldClear {
            fingerprint: fingerprint.into(),
        },
        hold: Some(AccessHold {
            key: vault_key(fingerprint),
            length: HOLD,
            what: "let a phone use the vault",
        }),
    })
}

/// The permission switch's identity, also used to look up its hold progress.
pub fn permission_key(fingerprint: &str, class: Class) -> String {
    format!("permit-{fingerprint}-{}", class_word(class))
}

/// A phone's vault control identity, also used to look up its hold progress.
pub fn vault_key(fingerprint: &str) -> String {
    format!("vault-{fingerprint}")
}

/// The words on a control while its hold is under way.
pub const KEEP_HOLDING: &str = "Keep holding…";

/// The words while a permission change is on its way.
pub const CHANGING: &str = "Changing…";

/// The words while a request to allow vault use is on its way.
pub const ALLOWING: &str = "Allowing…";

/// How far a device access change has got, for the card it belongs to.
pub enum AccessStatus {
    /// No change is on its way and there is no refusal to show.
    Ready,
    /// A change is on its way; the person may have to answer a prompt.
    Changing,
    /// The change did not return a successful reply, in words for the person.
    Failed(String),
}

fn access_status(mine: Option<&(Write, WriteStatus)>) -> AccessStatus {
    match mine {
        Some((_, WriteStatus::Sending)) => AccessStatus::Changing,
        Some((_, WriteStatus::Answered(Err(failure)))) => {
            AccessStatus::Failed(super::remote::refusal_words(failure, true))
        }
        _ => AccessStatus::Ready,
    }
}

/// The last change to either permission on this computer's card.
pub fn permission_status(state: &RemotePairing, fingerprint: &str) -> AccessStatus {
    access_status(
        state.last_write(Op::CallosumRemotePairingPermissionSet).filter(|(write, _)| {
            matches!(write, Write::PermissionSet { fingerprint: f, .. } if f == fingerprint)
        }),
    )
}

/// The last change to this phone's vault access.
pub fn vault_status(state: &RemotePairing, fingerprint: &str) -> AccessStatus {
    access_status(state.last_write(Op::CallosumVaultHoldClear).filter(
        |(write, _)| matches!(write, Write::VaultHoldClear { fingerprint: f } if f == fingerprint),
    ))
}
