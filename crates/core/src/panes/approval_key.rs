//! What the screens for answering another computer's approvals say: the row
//! on a paired computer's Computers page, this computer's own row for
//! approving permission requests, a card from a paired computer that needs
//! the person, and "Confirm it's you" for the presence requests it sends.
//! The cards follow the phone's presence prompts, but name this computer's
//! check: Touch ID, Windows Hello or a password. The Computers rows say
//! whether this desktop can approve permissions on each computer and offer
//! only the actions available in the current setup state.

use crate::{
    approval_registration::{
        Busy, ConfirmReason, ConnectedDevices, DeviceFailure, Failure, KeyFailure, LocalNote,
        LocalState, Permission, PermissionNote, Vault,
    },
    panes::computer_check,
    wire::consent::ON_YOUR_PHONE,
    wire::paired_approval::{
        presence::{AnswerRefusal, BadStatement, EndReason},
        registration::{PhoneKeysRefusal, RemoveRefusal, StatusRefusal, VouchRefusal},
    },
};

pub mod first_allow;
pub mod shared_settings;
#[cfg(test)]
mod tests;
pub mod turned_off;
pub mod vault_kept;

/// The row's label on a paired computer's page.
pub const ROW_LABEL: &str = "Answer approvals that need you";
/// The row's label on this computer's own entry.
pub const HERE_ROW_LABEL: &str = "Approve permission requests";
pub const SET_UP: &str = "Set up\u{2026}";
/// Vouch again for the key a paired computer already holds, so it counts for
/// permission approvals there.
pub const SET_UP_AGAIN: &str = "Set up again\u{2026}";
/// Read the current status again, without repeating a change.
pub const CHECK_AGAIN: &str = "Check again";
pub const TURN_OFF: &str = "Turn off";
pub const TURNING_OFF: &str = "Turning off\u{2026}";
pub const SETTING_UP: &str = "Setting up\u{2026}";
/// A card's button in Allow's place before this computer is set up.
pub const SET_UP_APPROVALS: &str = "Set up approvals";
/// The button that sends a typed confirmation Connected Devices asked for.
pub const CONFIRM: &str = "Confirm";
pub const CANCEL: &str = "Cancel";
/// A paired card's Allow once this computer can answer it; the check's
/// badge follows it.
pub const APPROVE: &str = "Approve";
pub const DIALOG_TITLE: &str = computer_check::VERIFY;
pub const DECLINE: &str = "Decline";
pub const SHARED_GUIDE: &str = "Close hides it here. Decline ends it on all devices.";
pub const SHARED_ENDED: &str = "This request was answered or withdrawn.";
pub const LOCAL_WATCH_CLOSED: &str = "CortexKit isn’t connected right now.";
pub const APPROVING: &str = "Approving\u{2026}";
pub const DECLINING: &str = "Declining\u{2026}";
/// The vault refused the paired card's signed answer.
pub const VAULT_REFUSED: &str = "The vault didn\u{2019}t accept your answer.";
/// The vault's reply to the paired card's signed answer never came: it may
/// have taken it.
pub const VAULT_UNCONFIRMED: &str =
    "The vault didn\u{2019}t confirm whether it received your answer.";
pub const DETAILS: &str = "Details";
pub const FOOT: &str = "You can answer only on the computer showing this window.";
pub const EXPIRED: &str = "The request expired.";
pub const WITHDRAWN: &str = "The request was withdrawn.";
pub const ALREADY_ANSWERED: &str = "This request was already answered or withdrawn.";
pub const EXPIRED_BEFORE_ANSWER: &str = "The request expired before your answer arrived.";
pub const UNSENT: &str = "Couldn\u{2019}t send your answer.";
pub const TYPED_EXPIRED: &str = "The confirmation expired. Nothing changed.";
pub const DECLINED_CHECK: &str = concat!(
    "Not set up. ",
    computer_check::verify_its_you!(did_not_complete),
    "."
);
/// The daemon's check, where it is this computer's check (Linux), was declined.
pub const DECLINED_APPROVAL: &str =
    "Verifying it\u{2019}s you didn\u{2019}t complete. Nothing was sent.";
/// No check of the person can be shown here now, so nothing is signed.
pub const CHECK_UNAVAILABLE: &str =
    "This computer can\u{2019}t ask you to verify it\u{2019}s you yet.";

/// A Computers row's state while no read has answered over the current link
/// or connection, or while a press's own read is out.
pub const READING: &str = "Checking approval setup\u{2026}";
/// A Computers row's state while set-up waits on this computer's check of
/// the person.
pub const FINISH_SETUP: &str = "Verify it\u{2019}s you to finish setup.";
pub const TURNING_OFF_APPROVALS: &str = "Turning off approvals\u{2026}";
/// Ready, with a key guarded by a fingerprint, face or Windows Hello.
pub const READY: &str = "On. This computer asks you to verify it\u{2019}s you when you approve.";
/// Ready, with a key guarded by a password alone, on any system.
pub const PASSWORD_ONLY: &str =
    "On with your password. This is weaker than a fingerprint or face check.";
pub const HERE_OFF: &str =
    "Off. Only requests that count on all your computers, and changes to settings, need it.";
/// This computer's registration or removal went out, or may have, and the
/// read after it didn't answer.
pub const HERE_UNCONFIRMED: &str = "This computer hasn\u{2019}t confirmed the change yet.";
pub const CHECK_FAILED: &str = "Couldn\u{2019}t check approval setup.";
/// This computer can't check the person now, so its approvals can't be
/// relied on.
pub const CANT_CONFIRM_NOW: &str =
    "This computer can\u{2019}t ask you to verify it\u{2019}s you right now.";
/// A key is registered that this computer's key store, once looked at,
/// doesn't hold, and the store holds none. Why isn't known: Windows Hello may
/// have been set up again, a keyring made anew, or the files moved here from
/// another computer.
pub const KEY_GONE: &str = "Needs setting up again: this computer\u{2019}s saved key is gone.";
/// A key is registered, and this computer's key store holds another one.
pub const DIFFERENT_KEY: &str =
    "Needs setting up again: this computer has a different approval key.";
/// Under a row that offers to put a new key in the place of the registered
/// one. Another computer checks who signed a permission only when it first
/// gets it.
pub const STAYS_ALLOWED: &str = "What you allowed before stays allowed. A computer that was off \
                                 then may ask you again.";
/// This desktop's approval key is locked, half-made or protected, or a paired
/// computer relies on one that is.
pub const KEY_UNAVAILABLE: &str = "This computer\u{2019}s approval key is unavailable.";
/// Set up again's confirmation is out.
pub const SETTING_UP_AGAIN: &str =
    "On for other approvals. Verify it\u{2019}s you to finish setup.";
/// The note under a row whose set-up ended without registering the key.
pub const NOT_CONFIRMED: &str = "Approval setup wasn\u{2019}t confirmed.";
/// The note under a row whose press found Connected Devices busy.
pub const WAIT: &str = "Wait before trying again.";
/// The note under this computer's row after a Turn off that didn't go
/// through.
pub const TURN_OFF_FAILED: &str = "Couldn\u{2019}t turn off approvals.";

pub const SAVED_SIGN_INS_AND_KEYS: &str = "Saved sign-ins and keys";
pub const TRY_VAULT_AGAIN: &str = "Try again";

pub struct VaultRow {
    pub status: String,
    pub retry: bool,
}

pub fn vault_setup_row(facts: &Facts<'_>) -> Option<VaultRow> {
    if !facts.set_up() {
        return None;
    }
    let other = facts.other;
    let (status, retry) = match facts.vault? {
        Vault::Ready => return None,
        Vault::Registering => (format!("Setting up access on {other}…"), false),
        Vault::Held => (
            format!("The Credential Vault is on hold on {other}."),
            false,
        ),
        Vault::None => (format!("Access hasn’t been set up on {other}."), true),
        Vault::Failed(Failure::Unreachable) | Vault::OutcomeUnknown => (
            format!("The Credential Vault on {other} hasn’t confirmed access."),
            true,
        ),
        Vault::Conflict => (
            format!("The Credential Vault on {other} already has different keys for this app."),
            true,
        ),
        Vault::Failed(_) => (
            format!("The Credential Vault on {other} couldn’t set up access."),
            true,
        ),
    };
    Some(VaultRow { status, retry })
}

/// The system this computer runs, which decides what its check is called.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Windows,
    Linux,
}

impl System {
    pub fn this() -> Self {
        match std::env::consts::OS {
            "macos" => Self::Mac,
            "windows" => Self::Windows,
            _ => Self::Linux,
        }
    }
}

/// This computer's check of the person, as its approval key takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Check {
    pub system: System,
    /// A key guarded by the computer's password alone: a Mac with no Touch
    /// ID, and every Linux computer.
    pub password_only: bool,
}

impl Check {
    /// The check of a key not made yet: the one the system offers.
    pub fn offered(system: System) -> Self {
        Self {
            system,
            password_only: system == System::Linux,
        }
    }
}

/// The presence dialog's button that answers yes, after the person verifies
/// it's them on this computer.
pub const VERIFY_TO_APPROVE: &str = computer_check::TO_APPROVE;

/// A card's button while this computer's check is open.
pub const WAITING: &str = computer_check::SHORT_WAITING;

/// The colour role of the row's state line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Off,
    On,
    Warn,
}

/// What this desktop's key store holds, as far as it has been looked at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    /// Not looked at yet, or it couldn't be read.
    Unknown,
    /// No key, or one the system no longer lets be used.
    Missing,
    Found {
        password_only: bool,
    },
    /// This computer has no key store. The Credential Vault can keep a key
    /// for its own requests, but none for another computer's.
    NoStore,
}

/// What the paired computer's Connected Devices last said it holds for this
/// desktop, read before any set-up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Remote {
    Unknown,
    None,
    /// A key is registered; `ours` when it is the key this desktop holds.
    Registered {
        ours: bool,
    },
}

/// Everything the words for one paired computer depend on.
pub struct Facts<'a> {
    /// The paired computer's name.
    pub other: &'a str,
    /// This computer's name, as that computer's Computers page lists it.
    pub here: &'a str,
    /// This app's own fingerprint, as that computer knows it.
    pub app: Option<&'a str>,
    pub system: System,
    pub key: KeyState,
    pub remote: Remote,
    /// What the registration rules hold for the computer, if anything.
    pub devices: Option<ConnectedDevices>,
    pub vault: Option<&'a Vault>,
    pub busy: Option<Busy>,
    pub setup_failure: Option<KeyFailure>,
    pub turn_off_failure: Option<&'a Failure<RemoveRefusal>>,
    /// The summary of a typed confirmation Connected Devices waits for.
    pub typed: Option<&'a str>,
    /// A typed confirmation ran out before it was sent.
    pub typed_expired: bool,
}

impl Facts<'_> {
    pub fn check(&self) -> Check {
        check_of(self.system, self.key)
    }

    /// Whether this desktop can answer the computer's requests now.
    pub fn set_up(&self) -> bool {
        self.devices == Some(ConnectedDevices::Registered)
            && matches!(self.key, KeyState::Found { .. })
    }

    /// Whether nothing on this computer can answer the other one's requests:
    /// it has no key store for the key they need.
    pub fn elsewhere(&self) -> bool {
        self.key == KeyState::NoStore
    }

    /// Whether what this computer can do for the other one is being read
    /// again or can't be told yet: a status read on its own, a state an
    /// unanswered write left unsettled, or a key registered there while
    /// this computer's own key store hasn't been read.
    pub fn checking(&self) -> bool {
        self.busy == Some(Busy::Checking)
            || (self.busy.is_none()
                && self.typed.is_none()
                && (matches!(
                    self.devices,
                    Some(ConnectedDevices::Unknown | ConnectedDevices::ConfirmOutcomeUnknown)
                ) || (self.key == KeyState::Unknown
                    && matches!(self.remote, Remote::Registered { .. }))))
    }

    /// Why this desktop needs setting up again, if a key is registered
    /// there that it can no longer use.
    fn again(&self) -> Option<&'static str> {
        match (&self.devices, self.key, self.remote) {
            (Some(ConnectedDevices::RegisteredElsewhere(_)), KeyState::Found { .. }, _)
            | (_, KeyState::Found { .. }, Remote::Registered { ours: false }) => {
                Some(DIFFERENT_KEY)
            }
            (_, KeyState::Missing, Remote::Registered { .. }) => Some(KEY_GONE),
            _ => None,
        }
    }
}

/// The check a key in `key` takes, or the one `system` offers while there is
/// no such key.
fn check_of(system: System, key: KeyState) -> Check {
    match key {
        KeyState::Found { password_only } => Check {
            system,
            password_only,
        },
        _ => Check::offered(system),
    }
}

/// A sentence saying why something didn't go through, with the service's
/// code for Details when the sentence doesn't name the cause.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub words: String,
    pub code: Option<String>,
    /// Set-up went through, and only the other computer's vault waits for a
    /// yes there: something left to do, not a failure.
    pub waits: bool,
}

impl Refusal {
    fn plain(words: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            code: None,
            waits: false,
        }
    }

    fn waiting(words: impl Into<String>) -> Self {
        Self {
            waits: true,
            ..Self::plain(words)
        }
    }

    fn coded(words: impl Into<String>, code: impl Into<String>) -> Self {
        Self {
            words: words.into(),
            code: Some(code.into()),
            waits: false,
        }
    }
}

/// What the row's button does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowAction {
    SetUp,
    /// On a paired computer's row, renew permission approval there with the
    /// existing key. On this computer's own, register a key in the place of
    /// one that is gone.
    SetUpAgain,
    /// Read the current status without repeating a change.
    CheckAgain,
    TurnOff,
    /// Send the typed confirmation Connected Devices asked for.
    Confirm,
    /// A button shown while something is under way, which does nothing.
    Busy,
}

/// A row on the Computers page: a paired computer's, or this computer's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub status: String,
    pub tone: Tone,
    pub button: String,
    pub action: RowAction,
    /// A second button beside a typed confirmation's Confirm.
    pub cancel: bool,
    /// A quiet Turn off before the button, which [`RowAction::TurnOff`]
    /// presses: Turn off then Check again, or Turn off then Set up again….
    pub turn_off: bool,
    pub refusal: Option<Refusal>,
    /// Why the last press here ended without a change, under the row in the
    /// warning colour. The row above it still says what stands.
    pub note: Option<String>,
    /// What this computer can and can't answer, under the row, in the quiet
    /// colour.
    pub scope: Option<&'static str>,
}

impl Row {
    /// A row with one button, or none when `button` is empty, and nothing
    /// under it.
    fn plain(status: impl Into<String>, tone: Tone, button: &str, action: RowAction) -> Self {
        Self {
            status: status.into(),
            tone,
            button: button.into(),
            action,
            cancel: false,
            turn_off: false,
            refusal: None,
            note: None,
            scope: None,
        }
    }

    /// Nothing to press until the read says where things stand.
    fn reading() -> Self {
        Self::plain(READING, Tone::Off, "", RowAction::Busy)
    }

    /// A set-up under way, whose button shows it but can't be pressed.
    fn setting_up(status: &str) -> Self {
        Self::plain(status, Tone::Off, SETTING_UP, RowAction::Busy)
    }

    fn turning_off() -> Self {
        Self::plain(
            TURNING_OFF_APPROVALS,
            Tone::Off,
            TURNING_OFF,
            RowAction::Busy,
        )
    }

    /// A typed confirmation's whole summary in place of the status, with
    /// Cancel then Confirm.
    fn typed(summary: &str) -> Self {
        Self {
            cancel: true,
            ..Self::plain(summary, Tone::Off, CONFIRM, RowAction::Confirm)
        }
    }

    /// Ready, with Turn off. A key the computer's password alone guards is
    /// weaker on every system, and says so.
    fn ready(check: Check) -> Self {
        if check.password_only {
            Self::plain(PASSWORD_ONLY, Tone::Warn, TURN_OFF, RowAction::TurnOff)
        } else {
            Self::plain(READY, Tone::On, TURN_OFF, RowAction::TurnOff)
        }
    }

    /// Set up again, for a registered key that this computer doesn't have:
    /// `status` says which. `action` registers the one it has, or a new one.
    fn again(status: &str, action: RowAction) -> Self {
        Self {
            scope: Some(STAYS_ALLOWED),
            ..Self::plain(status, Tone::Warn, SET_UP_AGAIN, action)
        }
    }

    /// Check again, after Turn off where `turn_off`.
    fn check_again(status: impl Into<String>, tone: Tone, turn_off: bool) -> Self {
        Self {
            turn_off,
            ..Self::plain(status, tone, CHECK_AGAIN, RowAction::CheckAgain)
        }
    }
}

/// What the registration rules say about permission approvals on a paired
/// computer, beside the [`Facts`] its cards share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Permit<'a> {
    pub permission: Permission,
    /// Why the last Set up again there ended without a change.
    pub note: Option<PermissionNote>,
    /// The whole summary of Set up again's typed confirmation. A view that
    /// didn't start that Set up again draws [`Observer::row`] instead.
    pub typed: Option<&'a str>,
}

/// Everything the row for this computer itself depends on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Here<'a> {
    pub system: System,
    pub key: KeyState,
    pub state: LocalState,
    pub note: Option<LocalNote>,
    /// The whole summary of the typed confirmation waiting for Confirm. A
    /// view that didn't start that set-up draws [`Observer::row`] instead.
    pub typed: Option<&'a str>,
    /// A read over the current connection found this desktop's current key
    /// registered, and nothing has been written since, so Turn off stays
    /// even when a later read failed.
    pub registered: bool,
    /// The Credential Vault keeps this computer's key, or would make it.
    pub vault: bool,
}

/// A blank summary gives the person nothing to review before confirming.
fn summary(typed: Option<&str>) -> Option<&str> {
    typed.filter(|summary| !summary.trim().is_empty())
}

/// The row on a paired computer's page, with what permission approvals
/// there rely on. Before the first read over the current link answers it
/// says the setup is being checked, rather than leave the row out or guess.
/// A read in the background leaves the row and its controls as they were
/// until it answers, since the rules only show a press's own read as
/// [`Permission::Reading`].
pub fn paired_row(f: &Facts, p: &Permit) -> Row {
    match f.busy {
        Some(Busy::TurningOff) => return Row::turning_off(),
        // Set-up's confirmation was lost: the read that follows says what it
        // left.
        Some(Busy::SettingUp) if f.devices == Some(ConnectedDevices::ConfirmOutcomeUnknown) => {
            return Row::reading();
        }
        Some(Busy::SettingUp) => return Row::setting_up(FINISH_SETUP),
        Some(Busy::Checking) => return Row::reading(),
        None => {}
    }
    if f.elsewhere() {
        return vault_kept::paired(f.other);
    }
    if let Some(summary) = summary(f.typed) {
        return Row::typed(summary);
    }
    let other = f.other;
    // Turn off and Set up again press on the registration the presence and
    // vault cards rely on, so they are offered only while it is confirmed.
    let registered = f.set_up();
    let (row, unconfirmed) = match p.permission {
        Permission::Reading => return Row::reading(),
        Permission::SettingUpAgain => return Row::setting_up(SETTING_UP_AGAIN),
        Permission::ConfirmingAgain => {
            return summary(p.typed).map_or_else(|| Row::setting_up(SETTING_UP_AGAIN), Row::typed);
        }
        Permission::Off => (
            Row::plain(
                format!("Off. Set up this desktop to answer approvals on {other}."),
                Tone::Off,
                SET_UP,
                RowAction::SetUp,
            ),
            false,
        ),
        Permission::Eligible if registered => (Row::ready(f.check()), false),
        Permission::Lost if registered => (
            Row {
                turn_off: true,
                ..Row::plain(
                    permissions_lost(other),
                    Tone::Warn,
                    SET_UP_AGAIN,
                    RowAction::SetUpAgain,
                )
            },
            false,
        ),
        // The read found this desktop's key, but the registration Turn off
        // relies on, or the key store's own answer, hasn't caught up yet.
        Permission::Eligible | Permission::Lost => return Row::reading(),
        Permission::Unverified => (
            Row::check_again(permissions_unverified(other), Tone::Warn, registered),
            false,
        ),
        // Another key, or none where one was registered: set-up as before
        // makes and registers a new one, never vouching again for the old.
        Permission::RegisteredElsewhere => match f.again() {
            Some(again) => (Row::again(again, RowAction::SetUp), false),
            // The key store hasn't been looked at yet.
            None => return Row::reading(),
        },
        // The key registered there is locked or half-made here, and protected
        // since that computer relies on it.
        Permission::KeyUnavailable => (Row::check_again(KEY_UNAVAILABLE, Tone::Warn, false), false),
        Permission::CheckFailed => (
            Row::check_again(CHECK_FAILED, Tone::Warn, registered),
            false,
        ),
        Permission::SetupUnconfirmed => (
            Row::check_again(
                format!("{other} hasn\u{2019}t confirmed setup yet."),
                Tone::Off,
                false,
            ),
            true,
        ),
        // The removal may have applied, so Turn off isn't offered again.
        Permission::TurnOffUnconfirmed => (
            Row::check_again(change_unconfirmed(other), Tone::Off, false),
            true,
        ),
    };
    Row {
        // A change that may have applied is not one where nothing changed,
        // as most refusals say.
        refusal: if unconfirmed { None } else { refusal(f) },
        note: p.note.as_ref().map(|note| permission_note(note, other)),
        ..row
    }
}

/// The row for this computer itself, from its own Connected Devices and
/// the key store's approval slot. A read in the background leaves the row
/// and its controls as they were until it answers, since the rules only
/// show a press's own read as [`LocalState::Reading`].
pub fn here_row(h: &Here) -> Row {
    let row = match h.state {
        LocalState::Reading => return Row::reading(),
        LocalState::SettingUp if h.vault => return Row::setting_up(vault_kept::SETTING_UP),
        LocalState::SettingUp => return Row::setting_up(FINISH_SETUP),
        LocalState::TurningOff => return Row::turning_off(),
        LocalState::Confirming => {
            return summary(h.typed).map_or_else(|| Row::setting_up(FINISH_SETUP), Row::typed);
        }
        LocalState::Off => Row::plain(HERE_OFF, Tone::Off, SET_UP, RowAction::SetUp),
        LocalState::On if h.vault => vault_kept::on(),
        LocalState::On => match h.key {
            KeyState::Found { .. } => Row::ready(check_of(h.system, h.key)),
            // Which check guards the key isn't known until the key store
            // has been looked at.
            _ => return Row::reading(),
        },
        LocalState::DifferentKey if h.vault => vault_kept::another_key(),
        LocalState::DifferentKey => Row::again(DIFFERENT_KEY, RowAction::SetUpAgain),
        LocalState::KeyGone => Row::again(KEY_GONE, RowAction::SetUpAgain),
        LocalState::KeyUnavailable => Row::check_again(KEY_UNAVAILABLE, Tone::Warn, false),
        LocalState::CheckUnavailable => {
            Row::check_again(CANT_CONFIRM_NOW, Tone::Warn, h.registered)
        }
        LocalState::NotServed => Row::check_again(CHECK_UNAVAILABLE, Tone::Warn, false),
        LocalState::CheckFailed => Row::check_again(CHECK_FAILED, Tone::Warn, h.registered),
        LocalState::Unconfirmed => Row::check_again(HERE_UNCONFIRMED, Tone::Off, false),
    };
    Row {
        note: h.note.as_ref().map(|note| local_note(note).to_owned()),
        ..row
    }
}

pub const HERE_WAITING: &str = "Not allowed yet. Until then, approvals you give here don’t count.";
pub const HERE_REMOVED: &str = "Not allowed. Approvals you give here don’t count.";

/// Connected Devices can have registered our key without the service having
/// allowed it to approve. The approver list can refine On, but no other setup state.
pub fn here_row_with_approver(h: &Here, own: Option<&super::computers::approvers::Own>) -> Row {
    use super::computers::approvers::{NOT_VERIFIED, OwnStatus, VERIFYING};

    let mut row = here_row(h);
    if h.state == LocalState::On
        && row.action == RowAction::TurnOff
        && let Some(own) = own
    {
        row.tone = Tone::Warn;
        row.status = match own.status {
            OwnStatus::Waiting => HERE_WAITING,
            OwnStatus::Removed => HERE_REMOVED,
            OwnStatus::Verifying => VERIFYING,
            OwnStatus::NotVerified => NOT_VERIFIED,
        }
        .into();
        if own.status == OwnStatus::Verifying {
            row.action = RowAction::Busy;
            row.button.clear();
        }
    }
    row
}

/// A paired computer still accepts this desktop's other approvals but no
/// longer its permission approvals, with the same key: Set up again renews
/// them.
pub fn permissions_lost(other: &str) -> String {
    format!("On for other approvals. Set up again to approve permissions on {other}.")
}

/// A paired computer accepts this desktop's other approvals, and whether it
/// accepts permission approvals couldn't be read.
pub fn permissions_unverified(other: &str) -> String {
    format!("On for other approvals. Couldn\u{2019}t verify permission approvals on {other}.")
}

/// Turning approvals off on a paired computer may or may not have applied.
pub fn change_unconfirmed(other: &str) -> String {
    format!("{other} hasn\u{2019}t confirmed the change yet.")
}

/// On a request, where to go when the registered key isn't this computer's
/// (`why`, [`KEY_GONE`] or [`DIFFERENT_KEY`]): the row in Computers has the
/// button.
pub fn again_in_computers(why: &str) -> String {
    format!("{why} Set up again in Computers.")
}

fn permission_note(note: &PermissionNote, other: &str) -> String {
    match note {
        PermissionNote::Expired => TYPED_EXPIRED.into(),
        PermissionNote::Wait => WAIT.into(),
        PermissionNote::VoucherRefused => {
            format!("This computer can\u{2019}t confirm desktops on {other}.")
        }
        PermissionNote::Unconfirmed(sentence) => sentence.clone(),
        PermissionNote::NotConfirmed => NOT_CONFIRMED.into(),
    }
}

fn local_note(note: &LocalNote) -> &str {
    match note {
        LocalNote::Expired => TYPED_EXPIRED,
        LocalNote::Wait => WAIT,
        LocalNote::TurnOffFailed => TURN_OFF_FAILED,
        LocalNote::Unconfirmed(sentence) => sentence,
        LocalNote::NotConfirmed => NOT_CONFIRMED,
        LocalNote::AnotherSince => vault_kept::ANOTHER_SINCE,
    }
}

fn set_up_guidance(f: &Facts) -> String {
    format!(
        "{} on this computer to let it approve on {}.",
        computer_check::VERIFY,
        f.other
    )
}

/// Why the last set-up or Turn off didn't go through, in the order the
/// person can act on: the newest attempt first.
pub fn refusal(f: &Facts) -> Option<Refusal> {
    if let Some(failure) = f.turn_off_failure {
        return Some(turn_off_refusal(f.other, failure));
    }
    if f.typed_expired {
        return Some(Refusal::plain(TYPED_EXPIRED));
    }
    if let Some(failure) = f.setup_failure {
        return Some(match failure {
            KeyFailure::Cancelled => Refusal::plain(DECLINED_CHECK),
            other => Refusal::coded(generic(f.other), format!("{other:?}")),
        });
    }
    match &f.devices {
        Some(ConnectedDevices::Failed(DeviceFailure::Confirm(failure))) => {
            return Some(confirm_refusal(f, failure));
        }
        Some(ConnectedDevices::Failed(DeviceFailure::ReadStatus(failure))) => {
            return Some(match failure {
                Failure::Unreachable => unreachable(f.other),
                Failure::Refused(StatusRefusal::VaultHeld) => {
                    Refusal::plain(held_back_setup(f.other, f.app))
                }
                Failure::Refused(code) => Refusal::coded(generic(f.other), status_code(code)),
                Failure::Malformed => Refusal::coded(generic(f.other), "unreadable reply"),
                Failure::Cancelled => Refusal::plain(generic(f.other)),
            });
        }
        _ => {}
    }
    match f.vault? {
        Vault::Held => Some(Refusal::waiting(held_back_setup(f.other, f.app))),
        Vault::Conflict => Some(Refusal::plain(format!(
            "{}\u{2019}s vault already holds other keys for this computer. Unpair and pair again to set up.",
            f.other
        ))),
        Vault::Failed(Failure::Unreachable) => Some(unreachable(f.other)),
        Vault::Failed(Failure::Refused(code)) => {
            Some(Refusal::coded(generic(f.other), vault_code(code)))
        }
        Vault::Failed(_) => Some(Refusal::coded(generic(f.other), "unreadable reply")),
        _ => None,
    }
}

/// A computer keeps its vault from an app that another computer added, until
/// a person there says yes. Only an app added within ten minutes of pairing
/// the two computers has that yes already. Set-up of approvals says the
/// person is to set up again once that computer allows the app.
pub fn held_back_setup(other: &str, app: Option<&str>) -> String {
    held_back(other, app, "set up again")
}

/// The same hold met while using an already set-up computer's vault, such as
/// allowing a card's access: after it is allowed there the person tries that
/// thing again rather than setting approvals up again.
pub fn held_back_try_again(other: &str, app: Option<&str>) -> String {
    held_back(other, app, "try again")
}

/// Both places name the same hold and command; only the last step differs.
/// Without this app's fingerprint as the other computer knows it, the
/// command cannot be given and the line says to allow it there instead.
fn held_back(other: &str, app: Option<&str>, then: &str) -> String {
    let first =
        format!("Alfonso on this computer may not use {other}\u{2019}s sign-ins and keys yet.");
    match app {
        Some(app) => format!(
            "{first} On {other}, run `ck callosum vault-hold clear {app}`, then {then} here."
        ),
        None => format!("{first} Allow it on {other}, then {then} here."),
    }
}

fn generic(other: &str) -> String {
    format!("Couldn\u{2019}t set up approvals on {other}. Nothing changed.")
}

fn unreachable(other: &str) -> Refusal {
    Refusal::plain(format!(
        "{other} can\u{2019}t be reached right now. Nothing changed."
    ))
}

fn confirm_refusal(f: &Facts, failure: &Failure<ConfirmReason>) -> Refusal {
    let reason = match failure {
        Failure::Unreachable => return unreachable(f.other),
        Failure::Cancelled => return Refusal::plain(DECLINED_CHECK),
        Failure::Malformed => return Refusal::coded(generic(f.other), "unreadable reply"),
        Failure::Refused(reason) => reason,
    };
    match reason {
        ConfirmReason::AppOnly => Refusal::plain(match f.system {
            System::Windows => {
                "CortexKit doesn’t recognize this copy of Alfonso. Close it and open Alfonso from the Start menu. If Windows asks, confirm that you want to open Alfonso."
            }
            System::Linux => {
                "CortexKit doesn’t recognize this copy of Alfonso. Close it and open Alfonso from the applications menu. If asked, confirm that you want to open Alfonso."
            }
            System::Mac => {
                "CortexKit doesn’t recognize this copy of Alfonso. Close it and open the installed copy from Applications."
            }
        }),
        ConfirmReason::PeerUnreachable { .. } => unreachable(f.other),
        ConfirmReason::ConfirmationRefused => Refusal::plain(DECLINED_CHECK),
        ConfirmReason::Unconfirmed { sentence, .. } => Refusal::plain(sentence),
        ConfirmReason::VouchRefused(VouchRefusal::NotAllowed) => {
            Refusal::plain(not_allowed(f.other, f.here))
        }
        ConfirmReason::NotPaired | ConfirmReason::VouchRefused(VouchRefusal::NotPaired) => {
            Refusal::plain(format!(
                "{} no longer lists this computer as paired. Pair them again, then set up.",
                f.other
            ))
        }
        other => Refusal::coded(generic(f.other), confirm_code(other)),
    }
}

/// Connected Devices' own sentence for a computer that doesn't let this one
/// introduce apps: the switch is on that computer's Computers page.
pub fn not_allowed(other: &str, here: &str) -> String {
    format!(
        "{other} doesn\u{2019}t let this computer add approval keys yet. On {other}, open Alfonso \u{2192} Computers and allow \u{201c}{here}\u{201d} to add desktop apps, or run `ck callosum remote-pair allow {} --add-classes app` there.",
        super::computers::hub::argument(here)
    )
}

/// The line on a card that the paired computer `other` filed before this
/// desktop's approval key counted there. It offers only Decline here, so
/// the line says where it can still be allowed.
pub fn filed_before_ready(other: &str) -> String {
    format!(
        "This request was made before this computer could approve it. Approve it on {other} or your phone, or decline it here."
    )
}

fn turn_off_refusal(other: &str, failure: &Failure<RemoveRefusal>) -> Refusal {
    match failure {
        Failure::Unreachable => Refusal::plain(format!(
            "Couldn\u{2019}t turn off: {other} can\u{2019}t be reached right now. Nothing changed."
        )),
        Failure::Refused(RemoveRefusal(code)) if code == "fed_peer_unreachable" => {
            turn_off_refusal(other, &Failure::Unreachable)
        }
        Failure::Refused(RemoveRefusal(code)) => {
            Refusal::coded("Couldn\u{2019}t turn off. Nothing changed.", code.clone())
        }
        Failure::Malformed | Failure::Cancelled => Refusal::coded(
            "Couldn\u{2019}t turn off. Nothing changed.",
            "unreadable reply",
        ),
    }
}

fn confirm_code(reason: &ConfirmReason) -> String {
    match reason {
        ConfirmReason::AppOnly => "fed_operator_app_only".into(),
        ConfirmReason::NotEnrolled => "fed_not_enrolled".into(),
        ConfirmReason::NotPaired => "fed_not_paired".into(),
        ConfirmReason::PeerUnreachable { .. } => "fed_peer_unreachable".into(),
        ConfirmReason::BadRequest => "fed_bad_request".into(),
        ConfirmReason::Busy => "fed_busy".into(),
        ConfirmReason::ConfirmationRefused => "fed_operator_confirmation_refused".into(),
        ConfirmReason::Unconfirmed { code, .. } => code.clone(),
        ConfirmReason::VouchRefused(reason) => format!(
            "fed_approval_key_refused: {}",
            match reason {
                VouchRefusal::NotAllowed => "not_allowed",
                VouchRefusal::NotPaired => "not_paired",
                VouchRefusal::BadKey => "bad_key",
                VouchRefusal::KeyTypeUnsupported => "key_type_unsupported",
                VouchRefusal::Unknown(code) => code,
            }
        ),
        ConfirmReason::ConfirmationStale => "fed_operator_confirmation_stale".into(),
        ConfirmReason::Unknown(code) => code.clone(),
    }
}

fn status_code(refusal: &StatusRefusal) -> String {
    match refusal {
        StatusRefusal::NotExposed | StatusRefusal::VaultHeld => "fed_not_exposed".into(),
        StatusRefusal::Invalid => "consent_key_invalid".into(),
        StatusRefusal::Unavailable => "consent_key_unavailable".into(),
        StatusRefusal::Unknown(code) => code.clone(),
    }
}

fn vault_code(refusal: &PhoneKeysRefusal) -> String {
    match refusal {
        PhoneKeysRefusal::NotFound => "not_found".into(),
        PhoneKeysRefusal::ApprovalKeyUnproven => "approval_key_unproven".into(),
        PhoneKeysRefusal::PhoneKeyConflict => "phone_key_conflict".into(),
        PhoneKeysRefusal::PhoneNotRegistered => "phone_not_registered".into(),
        PhoneKeysRefusal::InvalidParams => "invalid_params".into(),
        PhoneKeysRefusal::OutcomeUnknown => "fed_outcome_unknown".into(),
        PhoneKeysRefusal::NotExposed | PhoneKeysRefusal::VaultHeld => "fed_not_exposed".into(),
        PhoneKeysRefusal::Unknown(code) => code.clone(),
    }
}

/// Only the Computers row, approval card or dialog that started setup can
/// finish it. Other views point back there without repeating the question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Observer {
    OtherWindow,
    SameWindow,
}

impl Observer {
    pub fn words(self) -> &'static str {
        match self {
            Self::OtherWindow => "Finish setup in the other window.",
            Self::SameWindow => "Finish setup where you started it.",
        }
    }

    pub fn row(self) -> Row {
        Row::plain(self.words(), Tone::Off, "", RowAction::Busy)
    }
}

/// Where a card from the paired computer stands, for a card that needs the
/// person there or the vault there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardStage {
    /// This computer can't answer it yet: Set up approvals.
    NotSetUp,
    SettingUp,
    /// Connected Devices waits for a typed confirmation of set-up.
    Typed,
    /// Setup started in a different row, card, dialog or window.
    Observer(Observer),
    /// What this computer can do there is being read again; nothing to
    /// press meanwhile.
    Checking,
    /// Set up: Allow is offered, as "Approve with ‹check›" where the card
    /// needs the person.
    Ready,
    /// The card's press went out and its check is open or about to be.
    Waiting,
    /// This computer has no key store for the key the card needs, so only
    /// Decline is offered here.
    Phone,
    /// A card of this computer's own whose Allow also sets its approvals up:
    /// before the press, or at the step it has come to.
    First(Option<first_allow::Step>),
}

impl CardStage {
    /// Where the card stands for facts `f`, given whether a check is open
    /// for a press on this very card.
    pub fn of(f: &Facts, pressed_here: bool) -> Self {
        match f.busy {
            Some(Busy::SettingUp) => Self::SettingUp,
            Some(Busy::TurningOff | Busy::Checking) => Self::Checking,
            None if f.elsewhere() => Self::Phone,
            None if f.typed.is_some() => Self::Typed,
            None if f.checking() => Self::Checking,
            None if f.set_up() && pressed_here => Self::Waiting,
            None if f.set_up() => Self::Ready,
            None => Self::NotSetUp,
        }
    }
}

/// How a card's line is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// Where things stand, shown quiet, and only when the card has nothing
    /// more particular to say about the person's last press.
    Guidance,
    /// Why the last set-up didn't go through, shown as a failure.
    Refusal,
    /// Where to finish the current setup, even if an earlier press left a note.
    Observer,
    /// Connected Devices' own words that Confirm confirms: always shown
    /// while Confirm is offered, so nothing confirms unseen words.
    Summary,
}

/// What stands in Allow's place on such a card, and the line under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardFace {
    /// None keeps the card's own words for Allow.
    pub button: Option<String>,
    /// The choice runs this computer's check: the card ends it with the
    /// check's badge (Touch ID, Windows Hello or Password). Decline and
    /// set-up never carry it.
    pub check_badge: bool,
    pub notice: Option<(String, Line)>,
}

/// The face of a card that needs the person (`presence`) or is a vault
/// card (`!presence`), at `stage`.
pub fn card(f: &Facts, stage: CardStage, presence: bool) -> CardFace {
    let guidance = |words: String| Some((words, Line::Guidance));
    match stage {
        CardStage::NotSetUp => CardFace {
            button: Some(SET_UP_APPROVALS.into()),
            check_badge: false,
            notice: match refusal(f) {
                Some(refusal) => Some((refusal.words, Line::Refusal)),
                None => guidance(not_set_up_on(f.other)),
            },
        },
        CardStage::SettingUp => CardFace {
            button: Some(SETTING_UP.into()),
            check_badge: false,
            notice: guidance(set_up_guidance(f)),
        },
        CardStage::Typed => CardFace {
            button: Some(CONFIRM.into()),
            check_badge: false,
            notice: f.typed.map(|summary| (summary.to_owned(), Line::Summary)),
        },
        CardStage::Observer(observer) => CardFace {
            button: None,
            check_badge: false,
            notice: Some((observer.words().into(), Line::Observer)),
        },
        // Only a card of this computer's own is ever at a first Allow.
        CardStage::Checking | CardStage::First(_) => CardFace {
            button: None,
            check_badge: false,
            notice: guidance(checking(f.other)),
        },
        CardStage::Phone => CardFace {
            button: None,
            check_badge: false,
            notice: guidance(ON_YOUR_PHONE.into()),
        },
        CardStage::Ready => CardFace {
            // The card's own word; the check's badge goes at the end of the
            // choice (`check_badge`), drawn by the card.
            button: presence.then(|| APPROVE.to_owned()),
            check_badge: presence,
            notice: None,
        },
        CardStage::Waiting => CardFace {
            button: Some(WAITING.to_owned()),
            check_badge: false,
            notice: guidance(format!(
                "{} to approve this on {}.",
                computer_check::VERIFY,
                f.other
            )),
        },
    }
}

/// Before this computer can approve a change of its own settings.
pub const HERE_NOT_SET_UP: &str = "This computer isn\u{2019}t set up to approve yet.";
/// While the check for such an approval is open.
pub const HERE_VERIFY: &str = concat!(computer_check::verify_its_you!(), " to approve this.");
/// The signed approval went and the card still waits.
pub const HERE_NOT_TAKEN: &str =
    "Your approval wasn\u{2019}t taken. Answer this on your phone, or decline.";
/// The card changed while the check was open and can't be approved here now.
pub const HERE_CHANGED: &str =
    "Something changed while you were checking, so nothing was approved.";
/// The name of this computer to its own check of the person.
pub const THIS_COMPUTER: &str = "this computer";

/// The face, at `stage`, of a card this computer approves for itself. It has
/// no other computer to name, so its lines are this computer's own row's.
pub fn card_here(h: &Here, stage: CardStage) -> CardFace {
    let guidance = |words: &str| Some((words.to_owned(), Line::Guidance));
    let (button, notice) = match stage {
        CardStage::NotSetUp => (
            Some(SET_UP_APPROVALS),
            match &h.note {
                Some(note) => Some((local_note(note).to_owned(), Line::Refusal)),
                None => guidance(HERE_NOT_SET_UP),
            },
        ),
        CardStage::SettingUp => (Some(SETTING_UP), guidance(FINISH_SETUP)),
        CardStage::Typed => (
            Some(CONFIRM),
            summary(h.typed).map(|typed| (typed.to_owned(), Line::Summary)),
        ),
        CardStage::Observer(observer) => (None, Some((observer.words().into(), Line::Observer))),
        CardStage::Checking => (None, guidance(READING)),
        CardStage::Phone => (None, guidance(ON_YOUR_PHONE)),
        CardStage::Ready => (Some(APPROVE), None),
        CardStage::Waiting => (Some(WAITING), guidance(HERE_VERIFY)),
        CardStage::First(step) => return first_allow::face(step),
    };
    CardFace {
        button: button.map(str::to_owned),
        check_badge: stage == CardStage::Ready,
        notice,
    }
}

/// This desktop's key isn't registered on the paired computer `other`.
pub fn not_set_up_on(other: &str) -> String {
    format!("This computer isn\u{2019}t set up to approve on {other}.")
}

/// "Fonsos and Projects on Test VM asks:"
pub fn asks(asked_by: &str, other: &str) -> String {
    format!("{asked_by} on {other} asks:")
}

pub fn checking(other: &str) -> String {
    format!("Checking with {other}\u{2026}")
}

/// A presence request whose watch closed: it can't be answered until the
/// watch is open again.
pub fn watch_closed(other: &str) -> String {
    format!("{other} can\u{2019}t be reached right now.")
}

/// A presence request whose words don't match the digest it came with:
/// this computer won't sign words it can't tie to the request, so only a
/// decline can be sent.
pub const BAD_STATEMENT: &str =
    "This computer can\u{2019}t verify the request. You can only decline it.";

/// A presence answer whose result never came. It is never sent again; while
/// the watch is open the request's end still says how it went.
pub fn outcome_unknown(other: &str, still_checking: bool) -> String {
    let first = format!("Your answer may not have reached {other}.");
    if still_checking {
        format!("{first} {}", checking(other))
    } else {
        first
    }
}

/// A shared request names its source next to the countdown.
pub fn shared_source(asked_by: &str, other: &str) -> String {
    format!("{asked_by} on {other}")
}

fn countdown(expires_at_ms: u64, now_ms: i64) -> String {
    let left = (i128::from(expires_at_ms) - i128::from(now_ms)).max(0);
    let left = (left + 999) / 1000;
    format!("{}:{:02}", left / 60, left % 60)
}

/// "Expires in 1:54.", rounded up to the second.
pub fn expires_in(expires_at_ms: u64, now_ms: i64) -> String {
    format!("Expires in {}.", countdown(expires_at_ms, now_ms))
}

pub fn time_left(expires_at_ms: u64, now_ms: i64) -> String {
    format!("{} left", countdown(expires_at_ms, now_ms))
}

/// The reason the system's check window shows: what the person confirms.
pub fn check_reason(other: &str, summary: &str) -> String {
    use crate::visible_text::confirmation;
    format!(
        "confirm on {}: {}",
        confirmation(other),
        confirmation(summary)
    )
}

/// Why an answer to a presence request didn't go, as the dialog says it.
pub fn answer_refusal(other: &str, refusal: &AnswerRefusal) -> Refusal {
    match refusal {
        AnswerRefusal::UnknownRequest => Refusal::plain(ALREADY_ANSWERED),
        AnswerRefusal::Expired => Refusal::plain(EXPIRED_BEFORE_ANSWER),
        AnswerRefusal::BadStatement(reason) => Refusal::coded(
            format!("{other} couldn\u{2019}t check this computer\u{2019}s answer."),
            match reason {
                BadStatement::Canonical => "fed_presence_bad_statement: canonical".into(),
                BadStatement::Members => "fed_presence_bad_statement: members".into(),
                BadStatement::Signature => "fed_presence_bad_statement: signature".into(),
                BadStatement::Value => "fed_presence_bad_statement: value".into(),
                BadStatement::Unknown(code) => format!("fed_presence_bad_statement: {code}"),
                BadStatement::Unspecified => "fed_presence_bad_statement".into(),
            },
        ),
        AnswerRefusal::Unknown(code) => Refusal::coded(UNSENT, code.clone()),
    }
}

/// Why a request left before it was answered here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnswerFailure {
    KeyWaits,
    InvalidProof,
    AnsweredElsewhere,
    Other,
}

impl AnswerFailure {
    pub fn from_causes(causes: &[String]) -> Self {
        causes
            .iter()
            .find_map(|cause| match cause.as_str() {
                "approval_key_waits" => Some(Self::KeyWaits),
                "approval_proof_invalid" => Some(Self::InvalidProof),
                "answered_elsewhere" => Some(Self::AnsweredElsewhere),
                _ => None,
            })
            .unwrap_or(Self::Other)
    }

    pub fn words(self, computer: &str) -> String {
        match self {
            Self::KeyWaits => format!(
                "Your answer didn’t count. {computer} first asks whether this computer may approve for it. Confirm it there, or on another device that may."
            ),
            Self::InvalidProof => format!(
                "Your answer didn’t count, because {computer} couldn’t check it. Answer on {computer} instead."
            ),
            Self::AnsweredElsewhere => {
                "Your answer didn’t count. Someone answered on another device first.".into()
            }
            Self::Other => format!("Your answer didn’t count. Answer on {computer} instead."),
        }
    }
}

pub fn ended(reason: &EndReason) -> &'static str {
    match reason {
        EndReason::Withdrawn => WITHDRAWN,
        EndReason::Answered => ALREADY_ANSWERED,
        EndReason::Expired | EndReason::Unknown(_) => EXPIRED,
    }
}
