//! The Recovery card on the right of the Backup & Restore place: what lets a
//! new computer recover these backups, and, for an account made before
//! engram sealed its recovery copy with the vault's recovery key, the one
//! move that does. The recovery copy is the copy of the backup keys that a
//! new computer opens; engram once sealed it with a Backup and Restore code
//! of its own, which the app no longer shows.
//!
//! The backup overview names the key that seals the account's recovery copy.
//! Only the vault can tell whether that key also opens this computer's backup
//! of the vault.
//! The person's last press of Move stands in for the move's state until the
//! overview read after it answers.

use super::jobs::{self, Action};
use super::{DASH, Tone};
use crate::phrases::and_list;
use crate::wire::backup::{Failure, MoveState, Overview, WHO};
use crate::wire::recovery::Status;

/// The card's title.
pub const TITLE: &str = "Recovery";

/// The button that moves the recovery copy, after this computer's check.
pub const MOVE: &str = "Move to my recovery key\u{2026}";

/// The button that opens the vault's Recovery key strip on Sign-ins & keys.
pub const OPEN_SIGN_INS: &str = "Open Sign-ins & keys";

pub const SET_UP: &str = "Set up recovery key…";
pub const CANNOT_RECOVER: &str =
    "If you lose this computer, the sign-ins and keys saved on it can’t come back.";
pub const CANNOT_CHECK: &str = "Couldn’t check whether this computer has your recovery key.";

/// A read may still be on its way, or it may have failed with older data cached.
#[derive(Clone, Copy, Default)]
pub enum Read<T> {
    #[default]
    Pending,
    Answered(T),
    Failed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LocalKey {
    /// There is no account key to compare yet.
    #[default]
    NoAccountKey,
    Checking,
    Matches,
    NeedsSetup,
    CouldNotCheck,
}

impl LocalKey {
    pub fn compare(overview: Read<&Overview>, vault: Read<&Status>) -> Self {
        let account = match overview {
            Read::Pending => return Self::Checking,
            Read::Failed => return Self::CouldNotCheck,
            Read::Answered(overview) => overview.recovery_key.as_ref().filter(|key| key.set),
        };
        let Some(account) = account else {
            return Self::NoAccountKey;
        };
        let Some(id) = account.id.as_deref() else {
            return Self::CouldNotCheck;
        };
        match vault {
            Read::Pending => Self::Checking,
            Read::Failed => Self::CouldNotCheck,
            Read::Answered(status) if status.opened_by(id) => Self::Matches,
            Read::Answered(status) if status.recovery_key_unreadable => Self::CouldNotCheck,
            Read::Answered(_) => Self::NeedsSetup,
        }
    }

    /// The local warning is also used while this computer is joining the backup.
    pub fn warning(self) -> Option<(&'static str, Button)> {
        match self {
            Self::NeedsSetup => Some((CANNOT_RECOVER, Button::SetUp)),
            Self::CouldNotCheck => Some((CANNOT_CHECK, Button::TryAgain)),
            _ => None,
        }
    }
}

/// The vault's recovery key seals the recovery copy.
pub fn sealed() -> String {
    "Keep your recovery key safe. It brings these backups back if you lose all your computers, with a later version of CortexKit.".into()
}

/// The old code still seals the copy, and every computer can read a moved
/// one.
pub const READY: &str = "Move these backups to your recovery key. The old code then stops working.";
pub const READY_DETAILS: &str = "They’re still protected by the old Backup and Restore code. After the move, you keep only the recovery key.";

/// Under Move, once the person cancelled this computer's check for it.
pub const DECLINED: &str = concat!(
    "Nothing moved. ",
    crate::panes::computer_check::verify_its_you!(did_not_complete),
    "."
);

/// A cloud account whose vault has no recovery key yet: the move waits for
/// one.
pub const NO_KEY: &str = "Create a recovery key in Sign-ins & keys first, then press Move here.";
pub const NO_KEY_DETAILS: &str = "One recovery key then protects the vault and these backups.";

/// A computer that backs up only to itself, whose vault has no recovery key.
pub const NO_KEY_LOCAL: &str = "Create a recovery key in Sign-ins & keys. It protects your vault.";

/// engram's health code for a computer not set up for cloud backup, which
/// keeps its backups on this computer alone.
const LOCAL_ONLY: &str = "publish_cloud_not_configured";

/// The words for a move that waits for the computers `names` to update;
/// `None` is a computer whose name engram can't read.
pub fn waiting(names: &[Option<String>]) -> String {
    let mut who: Vec<String> = names.iter().flatten().cloned().collect();
    match names.iter().filter(|name| name.is_none()).count() {
        0 => {}
        1 => who.push("another computer".into()),
        unnamed => who.push(format!("{unnamed} other computers")),
    }
    let who = if who.is_empty() {
        "another computer".to_owned()
    } else {
        and_list(&who)
    };
    format!("Moving them to your recovery key waits for {who} to update CortexKit.")
}

/// What the person's last press of Move came to, until the overview read
/// after it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum After {
    /// Another computer must update before the move (`readers_not_ready`).
    Waiting,
    /// The person cancelled this computer's check (`operator_declined`).
    Declined,
    /// Anything else that moved nothing, or an answer that was lost, in
    /// plain words.
    Said(String),
}

/// What a press of Move that brought back no `moved` came to.
pub fn after(failure: &Failure) -> After {
    let Failure::Refused(refusal) = failure else {
        return After::Said(jobs::failure(Action::Move, failure));
    };
    After::Said(match refusal.code.as_str() {
        "readers_not_ready" => return After::Waiting,
        "operator_declined" => return After::Declined,
        "recovery_key_missing" => {
            "Your vault has no recovery key yet, so nothing moved. Create it in Sign-ins & keys first.".into()
        }
        "recovery_key_unavailable" => {
            "Your vault couldn\u{2019}t use its recovery key just now, so nothing moved. Try again later.".into()
        }
        "recovery_move_in_progress" => {
            "This computer is already moving them. Wait for its check to finish.".into()
        }
        "recovery_move_conflict" | "keystore_changed" => {
            "Another change to the backup keys came first, so nothing moved. Press Move again to try once more.".into()
        }
        "unavailable" => {
            format!("{WHO} couldn\u{2019}t finish its checks just now, so nothing moved. Try again later.")
        }
        "cloud_required" => "Only backups kept in the cloud move to a recovery key.".into(),
        _ => jobs::refusal(Action::Move, refusal),
    })
}

/// The button a card offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// [`MOVE`]: the move, through the input gate and this computer's check.
    Move,
    /// [`OPEN_SIGN_INS`]: the vault's Recovery key strip, to create the key.
    OpenSignIns,
    SetUp,
    TryAgain,
}

/// What the card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub line: String,
    /// The line warns: the vault has no recovery key.
    pub warn: bool,
    pub button: Option<Button>,
    /// Under the button: what the last press of Move came to, or that it
    /// waits for this computer's check.
    pub note: Option<(String, Tone)>,
}

impl Card {
    fn says(line: impl Into<String>) -> Self {
        Self {
            line: line.into(),
            warn: false,
            button: None,
            note: None,
        }
    }

    fn offers_move(note: Option<(String, Tone)>) -> Self {
        Self {
            button: Some(Button::Move),
            note,
            ..Self::says(READY)
        }
    }
}

/// The card for `overview`, and for the person's last press of Move:
/// `sending` while it waits for engram and this computer's check, `after`
/// once it moved nothing.
pub fn card(
    overview: Option<&Overview>,
    local_key: LocalKey,
    sending: bool,
    after: Option<&After>,
) -> Card {
    if let Some((line, button)) = local_key.warning() {
        return Card {
            warn: true,
            button: Some(button),
            ..Card::says(line)
        };
    }
    if local_key == LocalKey::Matches {
        return Card::says(sealed());
    }
    let Some(overview) = overview else {
        return Card::says(DASH);
    };
    if local_key == LocalKey::Checking {
        return Card::says(DASH);
    }
    let moving = overview.recovery_move.as_ref();
    let names = moving
        .filter(|moving| moving.state == MoveState::Waiting)
        .map_or(&[][..], |moving| &moving.waiting_for[..]);
    let declined = || Some((DECLINED.to_owned(), Tone::Quiet));
    if sending {
        return Card::offers_move(Some((super::WAITING_FOR_CHECK.into(), Tone::Quiet)));
    }
    match after {
        Some(After::Waiting) => return Card::says(waiting(names)),
        Some(After::Declined) => return Card::offers_move(declined()),
        _ => {}
    }
    let said = match after {
        Some(After::Said(words)) => Some((words.clone(), Tone::Danger)),
        _ => None,
    };
    match moving.map(|moving| moving.state) {
        Some(MoveState::Ready) => Card::offers_move(said),
        Some(MoveState::Declined) => Card::offers_move(said.or_else(declined)),
        Some(MoveState::Waiting) => Card::says(waiting(names)),
        Some(MoveState::Unknown) => Card::says(DASH),
        // Without a move to offer, a copy the recovery key doesn't seal
        // means the vault has no recovery key yet.
        None if overview.recovery_key.is_some() => Card {
            line: if overview.code.as_deref() == Some(LOCAL_ONLY) {
                NO_KEY_LOCAL
            } else {
                NO_KEY
            }
            .into(),
            warn: true,
            button: Some(Button::OpenSignIns),
            note: None,
        },
        // engram couldn't vouch for the copy it has cached.
        None => Card::says(DASH),
    }
}
