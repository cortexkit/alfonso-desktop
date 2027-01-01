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
use crate::gate::Operation;
use crate::phrases::and_list;
use crate::wire::Op;
use crate::wire::backup::{Failure, MoveState, Overview, WHO};
use crate::wire::recovery::{LockFinding, LockWaiting, Status};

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

pub const LOCK_QUESTION: &str =
    "Your account has a recovery key that this computer doesn’t know yet.";
pub const LOCK_DETAILS: &str = "If you set it up yourself, let it open this computer’s backup, too. Otherwise that key can’t bring back the sign-ins and keys saved here if you lose this computer.";
pub const LOCK_DETAILS_NO_TOO: &str = "If you set it up yourself, let it open this computer’s backup. Otherwise that key can’t bring back the sign-ins and keys saved here if you lose this computer.";
pub const LOCK_DETAILS_ENDS_KEY: &str = "If you set it up yourself, let it open this computer’s backup. Your earlier 24 words then no longer open it. Otherwise the new key can’t bring back the sign-ins and keys saved here if you lose this computer.";
pub const LOCK_CONFIRM: &str = "Let it open this backup";
pub const LOCK_NOT_ME: &str = "It wasn’t me…";
pub const LOCK_BACK: &str = "Back";
pub const OPEN_COMPUTERS: &str = "Open Computers";
pub const LOCK_NOT_ME_LINE: &str = "Then somebody else may have set it up.";
pub const LOCK_NOT_ME_DETAILS: &str = "Look at your computers, and remove any that you don’t know. Nothing has changed on this computer, and its backup still opens as before.";
pub const LOCK_NO_PAIR: &str = "The entry in your cloud backup doesn’t match your recovery key. Nothing changes on this computer.";
pub const LOCK_WRONG: &str = "The entry for your recovery key in the cloud backup isn’t yours.";
pub const LOCK_WRONG_DETAILS: &str = "Somebody may control one of your computers. Look at your computers, and remove any that you don’t know.";
pub const LOCK_STILL_OPENS: &str = "Your 24 words still open this computer’s backup.";

/// A separate face replaces the usual Recovery card only while the vault has
/// a finding. Looking at the advice does not answer the vault's question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LockCard {
    Question(LockQuestion),
    NotMe(LockQuestion),
    NoPair,
    WrongEntry { still_opens: bool },
}

pub fn lock_card(
    overview: Read<&Overview>,
    vault: Read<&Status>,
    not_me: Option<&LockQuestion>,
) -> Option<LockCard> {
    let Read::Answered(status) = vault else {
        return None;
    };
    match status.recovery_lock? {
        LockFinding::NeedsPerson => Some(match lock_question(vault) {
            Some(question) if Some(&question) == not_me => LockCard::NotMe(question),
            Some(question) => LockCard::Question(question),
            None => LockCard::NoPair,
        }),
        LockFinding::WrongEntry => Some(LockCard::WrongEntry {
            still_opens: LocalKey::compare(overview, vault) == LocalKey::Matches
                || status
                    .recovery_key_id
                    .as_deref()
                    .is_some_and(|id| status.opened_by(id)),
        }),
    }
}

/// A yes is tied both to the new entry and to the keys it would stop opening
/// the backup with. The same entry can have different consequences later.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockQuestion {
    pub pair: LockWaiting,
    ending_recovery_keys: Vec<String>,
    also_opens: bool,
}

impl LockQuestion {
    pub fn detail(&self) -> &'static str {
        if !self.ending_recovery_keys.is_empty() {
            LOCK_DETAILS_ENDS_KEY
        } else if self.also_opens {
            LOCK_DETAILS
        } else {
            LOCK_DETAILS_NO_TOO
        }
    }

    /// What a press on this question would authorize. The vault receives only
    /// the pair; the input gate records the consequences shown with it.
    pub fn operation(&self) -> Operation {
        Operation {
            kind: Op::VaultRecoveryLockConfirm.name(),
            target: self.pair.recovery_key_id.clone(),
            choice: serde_json::json!({
                "entry_sha256": self.pair.entry_sha256,
                "ending_recovery_keys": self.ending_recovery_keys,
                "also_opens": self.also_opens,
            })
            .to_string(),
        }
    }
}

pub fn lock_question(vault: Read<&Status>) -> Option<LockQuestion> {
    let Read::Answered(status) = vault else {
        return None;
    };
    if status.recovery_lock != Some(LockFinding::NeedsPerson) {
        return None;
    }
    let pair = status.recovery_lock_waiting.as_ref()?;
    let mut ending_recovery_keys: Vec<_> = status
        .recovery_opens_with
        .iter()
        .flatten()
        .filter(|id| status.recovery_key_id.as_ref() != Some(*id) && *id != &pair.recovery_key_id)
        .cloned()
        .collect();
    ending_recovery_keys.sort_unstable();
    ending_recovery_keys.dedup();
    let also_opens = ending_recovery_keys.is_empty()
        && status.recovery_opens_with.is_some()
        && status.recovery_key_id.is_some();
    Some(LockQuestion {
        pair: pair.clone(),
        ending_recovery_keys,
        also_opens,
    })
}

pub fn lock_operation(vault: Read<&Status>, drawn: &LockQuestion) -> Option<Operation> {
    (lock_question(vault).as_ref() == Some(drawn)).then(|| drawn.operation())
}

pub(crate) fn lock_gate_words(choice: &str) -> &'static str {
    let replaces = serde_json::from_str::<serde_json::Value>(choice).is_ok_and(|choice| {
        choice["ending_recovery_keys"]
            .as_array()
            .is_some_and(|ids| !ids.is_empty())
    });
    if replaces {
        "Let the new recovery key open this backup instead of the earlier 24 words"
    } else {
        LOCK_CONFIRM
    }
}

/// Every answer except a definite decline is followed by a read. No answer
/// authorizes another confirmation, including one for the same entry.
pub fn lock_read_after(answer: &Result<String, crate::wire::recovery::Failure>) -> bool {
    !matches!(answer, Err(crate::wire::recovery::Failure::Refused { code, .. }) if code == "approval_declined")
}

/// A refusal of a yes that still has the same question to answer after a read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockNotice {
    pub words: String,
    pub cannot_ask: bool,
}

pub fn lock_notice(failure: &crate::wire::recovery::Failure) -> Option<LockNotice> {
    use crate::sign_ins::recovery::words;
    use crate::vault_view::confirmation_check_words;
    use crate::wire::recovery::Failure;

    if matches!(failure, Failure::Refused { code, .. } if code == "approval_declined" || code == "lock_entry_changed")
    {
        return None;
    }
    let cannot_ask = matches!(failure, Failure::Refused { code, reason, .. }
        if code == "approval_unavailable" && matches!(reason.as_deref(), None | Some("operator_prompt_setup_required" | "no_presence")));
    let words = match failure {
        Failure::Lost | Failure::Unreadable => "It isn’t known whether it worked.".into(),
        Failure::Refused { code, reason, .. }
            if code == "approval_unavailable" && reason.as_deref() == Some("timeout") =>
        {
            "The check expired. Try again.".into()
        }
        Failure::Refused { code, .. } if code == "approval_invalid" => {
            "The computer didn’t accept the approval. It may have expired or been answered already."
                .into()
        }
        _ => failure
            .computer_check()
            .and_then(|refusal| confirmation_check_words(&refusal))
            .map(|line| format!("{line} Nothing changed."))
            .unwrap_or_else(|| words::refusal(failure).into()),
    };
    Some(LockNotice { words, cannot_ask })
}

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
