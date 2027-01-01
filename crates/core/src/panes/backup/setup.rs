//! What the Backup & Restore place says and offers while backup is being set up.

use super::Tone;
use crate::clock::Zone;
use crate::computer_labels::{Called, Machines};
use chrono::Datelike;

pub use crate::wire::backup::setup::{
    ComputerState, First, Invitation, Offer, PairedComputer, Reason, Setup, Start, State,
    WaitingBackups,
};

pub const INTRO: [&str; 2] = [
    "Your Fonsos, chats, memories, settings and saved keys, all encrypted.",
    "Project files come along only if you list them.",
];
pub const INTRO_DETAILS: [&str; 2] = [
    "Of a project’s files, only those you list in its .engram file.",
    "Everything is encrypted before it leaves this computer. Only your own computers and your recovery key can open it.",
];
pub const ENROLLMENT_DETAILS: &str = "Cloud backup is by invitation for now.";
pub const NEEDS_ACCOUNT: &str = "Sign in to see whether your account is invited to cloud backup.";
pub const STORAGE_LIMIT: &str = "Storage limit";
pub const AT_LIMIT: &str = "At the limit, new backups stop and nothing is deleted.";
pub const BACKUP_OFF: &str = "Backup is off";
pub const TURN_ON_OTHER: &str = "Turn on…";
/// The list of the account's other computers isn't known yet.
pub const LOOKING: &str = "Looking for your other computers…";
/// What the page may show of a computer's `setup`: nothing about a first backup
/// to an account that isn't known to be invited. A backup the account has
/// already keeps its page.
pub fn shown(setup: Option<Setup>) -> Option<Setup> {
    setup.filter(|setup| {
        let invited = setup.invitation == Invitation::Invited;
        invited || !setup.state.before_the_first()
    })
}

/// Whether to offer recovery without a computer that already has the backups.
const RECOVERY_KEY_OPENS_BACKUPS: bool = false;
pub const UNKNOWN_COMPUTER_NOTE: &str = "That computer could read the backups of every computer that joins it. Don’t join. Write to us, and we remove that backup.";

/// The line under the place's title while backup is off or being turned on.
pub fn status(state: State) -> (&'static str, Tone) {
    match state {
        State::WaitingForPerson | State::SettingUp => ("Turning on backup", Tone::Quiet),
        State::On => ("Backup is on. The first backup is running.", Tone::Ok),
        State::Copied => ("Paused", Tone::Warn),
        _ => (BACKUP_OFF, Tone::Quiet),
    }
}

/// The page head's line and tone while `setup` says backup isn't on yet.
/// While a computer whose entry is shared asks on itself, nothing has
/// changed before the answer: backups are still paused, as for `copied`.
pub fn head_status(setup: &Setup) -> (&'static str, Tone) {
    if setup.state == State::WaitingForPerson && setup.only_here {
        return ("Paused", Tone::Warn);
    }
    status(setup.state)
}

/// A storage choice in decimal GB (1,000,000,000 bytes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Limit {
    Ten,
    TwentyFive,
    #[default]
    Fifty,
}

impl Limit {
    pub const ALL: [Self; 3] = [Self::Ten, Self::TwentyFive, Self::Fifty];

    const fn gb(self) -> i64 {
        match self {
            Self::Ten => 10,
            Self::TwentyFive => 25,
            Self::Fifty => 50,
        }
    }

    pub const fn bytes(self) -> u64 {
        self.gb() as u64 * 1_000_000_000
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Ten => "10 GB",
            Self::TwentyFive => "25 GB",
            Self::Fifty => "50 GB",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    TurnOn,
    UseBackups,
    /// Uses the backups with a computer that was already asked, once every
    /// computer that is ready knows another history of the account.
    AskAgain,
    Pair,
    Cancel,
    TryAgain,
    SignIn,
    CreateRecoveryKey,
    UseRecoveryKey,
    UnknownComputer,
    Done,
    /// Gives this computer a backup of its own, apart from the computer it
    /// was copied from: `engram.backup_join` without a computer.
    OwnBackup,
}

impl Button {
    pub fn label(self) -> String {
        match self {
            Self::TurnOn => "Turn on backup".into(),
            Self::UseBackups => "Use these backups".into(),
            Self::Pair => "Pair with another computer…".into(),
            Self::Cancel => "Cancel".into(),
            Self::AskAgain | Self::TryAgain => "Try again".into(),
            Self::SignIn => "Sign in…".into(),
            Self::CreateRecoveryKey => "Create recovery key…".into(),
            Self::UseRecoveryKey => "Use my recovery key…".into(),
            Self::UnknownComputer => "I don’t know this computer".into(),
            Self::Done => "Done".into(),
            Self::OwnBackup => "Give this computer its own backup".into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Body {
    Enrollment(&'static str),
    Storage {
        note: Option<(&'static str, Tone)>,
    },
    Waiting {
        heading: &'static str,
        line: String,
        until: Option<String>,
    },
    Running {
        heading: String,
        line: String,
    },
    Approval(Approval),
    /// The account has backups, and it isn't known yet which paired computer
    /// has them.
    Looking {
        first: String,
        /// Why the last try changed nothing.
        failure: Option<String>,
    },
    Message(String, Tone),
    /// A computer that shares its backup entry with another one (`copied`),
    /// and the question it asks on itself before getting a backup of its own.
    Copied(Copied),
}

/// The card of a computer whose backup entry is shared with a copied one.
#[derive(Debug, PartialEq, Eq)]
pub struct Copied {
    /// "Verify it’s you" while the computer asks; none on the card itself.
    pub heading: Option<&'static str>,
    pub paragraph: String,
    /// The quiet line under the button's place: why the last try ended, or
    /// how long after a no the button stays off. None at the start and after
    /// `interrupted`, where nothing is said about the last try.
    pub note: Option<String>,
    /// On a paired computer's card, what stands in place of the button.
    pub in_button_place: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Approval {
    pub paragraphs: Vec<String>,
    pub detail: Option<String>,
    pub failure: Option<String>,
    /// What the person runs in a terminal about the failure.
    pub command: Option<&'static str>,
    /// Which computer the button asks for the keys.
    pub helper: Option<String>,
    pub recovery_note: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub body: Body,
    pub buttons: &'static [Button],
    /// Beside the button that brings the computer back into the backup: what
    /// becomes of the backups that still wait on it.
    pub waiting: Option<String>,
}

/// What this app remembers of a computer's setup beside what engram last said.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known<'a> {
    /// Only the local card can compare the vault's key to the backup account's.
    pub local_key: super::recovery::LocalKey,
    /// The person was asked to confirm the attempt that runs.
    pub asked_person: bool,
    /// The computers whose history didn't fit this one's, by id, the one
    /// asked longest ago first.
    pub disagreed: &'a [String],
    /// The computer named by an attempt whose answer was lost. Another press
    /// is the same attempt only if it names the same one.
    pub asking: Option<&'a str>,
    /// The service's own advice for a computer that can't ask "Verify it's
    /// you", shown after the sentence saying it can't check who is there.
    pub prompt: Option<&'a crate::wire::settings::lifecycle::OperatorPrompt>,
    /// Whether the 30 seconds after a "no" on a `copied` computer are still
    /// running, during which its button rests off.
    pub decline_paused: bool,
}

/// The computer that a press on the card asks for the keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Helper<'a> {
    pub computer: &'a PairedComputer,
    /// Every computer that is ready was asked already, and this is the one
    /// asked longest ago. Its history may have caught up since.
    pub again: bool,
}

/// Picks the computer to ask: the first that is ready and wasn't found to
/// disagree. None while no computer is ready.
pub fn helper<'a>(setup: &'a Setup, known: Known) -> Option<Helper<'a>> {
    let ready: Vec<_> = setup
        .computers
        .iter()
        .flatten()
        .filter(|computer| computer.state == ComputerState::Ready)
        .collect();
    let by_id = |id: &str| ready.iter().copied().find(|computer| computer.id == id);
    let disagreed = |computer: &PairedComputer| known.disagreed.contains(&computer.id);
    if let Some(computer) = known.asking.and_then(by_id) {
        return Some(Helper {
            computer,
            again: disagreed(computer),
        });
    }
    // engram doesn't say which computer disagreed. When this app didn't see
    // the attempt, the only one that is ready must be it.
    let only = setup.reason == Some(Reason::ComputersDisagree)
        && known.disagreed.is_empty()
        && ready.len() == 1;
    if !only && let Some(computer) = ready.iter().copied().find(|computer| !disagreed(computer)) {
        return Some(Helper {
            computer,
            again: false,
        });
    }
    known
        .disagreed
        .iter()
        .find_map(|id| by_id(id))
        .or_else(|| ready.first().copied())
        .map(|computer| Helper {
            computer,
            again: true,
        })
}

/// Files a report with what this computer's CortexKit knows.
const REPORT_COMMAND: &str = "ck doctor --issue";

/// The first-visit card for someone who can't yet turn backup on. Leave the
/// regular page in place if backup history is available or an update is needed.
pub fn enrollment(setup: &Setup, has_backups: bool) -> Option<Card> {
    if has_backups
        || setup.reason == Some(Reason::UpdateRequired)
        || !setup.state.before_the_first()
    {
        return None;
    }
    let (title, line, buttons): (_, _, &[_]) = if setup.state == State::NeedsAccount {
        (
            "Cloud backup needs a CortexKit account",
            NEEDS_ACCOUNT,
            &[Button::SignIn],
        )
    } else if setup.invitation == Invitation::NotInvited {
        (
            "Cloud backup is by invitation for now",
            "Your account hasn’t been invited yet. When it is, you can turn on backup here.",
            &[],
        )
    } else {
        return None;
    };
    Some(Card {
        title: title.into(),
        body: Body::Enrollment(line),
        buttons,
        waiting: None,
    })
}

pub fn card(
    setup: &Setup,
    known: Known,
    here: bool,
    name: &str,
    now: i64,
    zone: Zone,
) -> Option<Card> {
    use super::recovery::LocalKey;
    use Button as B;
    let can_read_everything =
        !here || matches!(known.local_key, LocalKey::NoAccountKey | LocalKey::Matches);
    let first = setup.first_computer.as_ref();
    let first_name = first.and_then(|first| named(first.name.as_deref()));
    let waiting_name = named(setup.waiting_for.as_deref()).or(first_name);
    // A joined computer's confirmation can last into another day. The first
    // computer's own confirmation keeps its short, same-day deadline.
    let join_wait = setup.waiting_for.is_some()
        || setup
            .computers
            .as_ref()
            .is_some_and(|computers| !computers.is_empty());
    let message = |words: &str| Body::Message(words.into(), Tone::Quiet);
    // What engram says next to a reason this app doesn't know could mean
    // anything, so nothing is offered beside it.
    let state = match (setup.state, setup.reason) {
        (State::On, _) => return None,
        (State::Failed, _) => State::Failed,
        (_, Some(Reason::Unknown)) => State::Unknown,
        (state, _) => state,
    };
    let (body, buttons): (Body, &[_]) = match state {
        // Offering a first backup would be wrong on a computer whose account
        // turns out to have one.
        State::Off if setup.checking => (message(CHECKING), &[]),
        State::Off => (
            Body::Storage {
                note: setup.reason.and_then(off_note),
            },
            &[B::TurnOn],
        ),
        State::NeedsAccount => (
            Body::Message(
                format!(
                    "Sign in to CortexKit on {} first.",
                    if here { "this computer" } else { name }
                ),
                Tone::Quiet,
            ),
            // Another computer's sign-in can't be opened from here.
            if here { &[B::SignIn] } else { &[] },
        ),
        State::NeedsCredit => (
            message("Your account needs credit before you can turn on backup."),
            &[],
        ),
        State::NeedsRecoveryKey => {
            let place = if here {
                String::new()
            } else {
                format!(" on {name}")
            };
            (
                message(&format!(
                    "Create your recovery key{place} first. With a later version of CortexKit, it can bring your backups back even if you lose every computer."
                )),
                if here { &[B::CreateRecoveryKey] } else { &[] },
            )
        }
        State::WaitingForPerson if setup.only_here => copied_parts(setup, known, here, name),
        State::WaitingForPerson => (
            Body::Waiting {
                heading: "Verify it’s you",
                // With no other computer to ask, the one that turns its
                // backup on asks the person itself.
                line: match waiting_name {
                    Some(name) => {
                        format!("Verify it\u{2019}s you on {name}, or in Alfonso on your phone.")
                    }
                    None if here => "Verify it\u{2019}s you on this computer.".into(),
                    None => format!("Verify it\u{2019}s you on {name}."),
                },
                until: setup.confirm_by_ms.and_then(|ms| {
                    if join_wait {
                        join_deadline(ms, now, zone)
                    } else {
                        zone.at(ms)
                            .map(|at| format!("Open until {}.", at.format("%H:%M")))
                    }
                }),
            },
            &[B::Cancel],
        ),
        State::SettingUp if setup.reason == Some(Reason::ComputerAway) => (
            Body::Running {
                heading: format!(
                    "Waiting for {}…",
                    waiting_name.unwrap_or("the other computer")
                ),
                line: "Turn it on again, and this goes on by itself.".into(),
            },
            &[B::Cancel],
        ),
        // Nothing to press but Cancel: until then the other computer would
        // turn down every request.
        State::SettingUp if setup.reason == Some(Reason::AskedTooOften) => {
            let who = if here { "This computer" } else { name };
            let again = setup
                .retry_at_ms
                .filter(|at| *at > now)
                .and_then(|at| day_and_time(at, now, zone))
                .map(|at| format!(" after {at}"))
                .unwrap_or_default();
            (
                Body::Running {
                    heading: "Waiting to ask again…".into(),
                    line: format!(
                        "The last requests weren’t allowed. {who} asks again by itself{again}."
                    ),
                },
                &[B::Cancel],
            )
        }
        State::SettingUp if let Some(trouble) = proxy_trouble(setup.reason, here, name) => (
            Body::Running {
                heading: "Waiting for the proxy…".into(),
                line: format!("{trouble} This goes on by itself once that changes."),
            },
            &[B::Cancel],
        ),
        // After a restart or a recovery, engram waits for the vault with no
        // attempt of a person behind it: no key, and nothing to cancel.
        State::SettingUp if setup.reason == Some(Reason::VaultUnavailable) => (
            Body::Running {
                heading: if here {
                    "Waiting for the Credential Vault…".into()
                } else {
                    format!("Waiting for the Credential Vault on {name}…")
                },
                line: "It’s locked or still starting. This goes on by itself once it answers."
                    .into(),
            },
            if setup.request_key.is_some() {
                &[B::Cancel]
            } else {
                &[]
            },
        ),
        State::SettingUp => (
            Body::Running {
                heading: "Setting up…".into(),
                line: "This takes less than a minute.".into(),
            },
            if known.asked_person {
                &[]
            } else {
                &[B::Cancel]
            },
        ),
        State::NeedsApproval => match setup.computers.as_deref() {
            Some(computers) => {
                let case = Case::of(computers, helper(setup, known));
                (
                    Body::Approval(approval(
                        setup,
                        computers,
                        first_name,
                        here,
                        name,
                        case,
                        now,
                        zone,
                        can_read_everything,
                    )),
                    case.buttons(here),
                )
            }
            None => (
                Body::Looking {
                    first: existing(setup, first_name, now, zone),
                    failure: approval_failure(setup, first_name, here, name, None),
                },
                &[],
            ),
        },
        State::KeysLost if setup.alone => (
            Body::Message(
                format!(
                    "{} No other computer has them. Your recovery key can bring your backups back with a later version of CortexKit.",
                    fell_out(state, here, name)
                ),
                Tone::Danger,
            ),
            if here && RECOVERY_KEY_OPENS_BACKUPS {
                &[B::UseRecoveryKey]
            } else {
                &[]
            },
        ),
        State::Removed | State::KeysLost => {
            let cause = fell_out(state, here, name);
            match setup.computers.as_deref() {
                Some(computers) => {
                    let case = Case::of(computers, helper(setup, known));
                    (
                        Body::Approval(comes_back(
                            cause,
                            setup,
                            computers,
                            first_name,
                            here,
                            name,
                            case,
                            now,
                            zone,
                            can_read_everything,
                        )),
                        case.buttons_back(here),
                    )
                }
                None => (
                    Body::Looking {
                        first: cause,
                        failure: approval_failure(setup, first_name, here, name, None),
                    },
                    &[],
                ),
            }
        }
        State::Failed if setup.reason == Some(Reason::OldBackupCleanup) => {
            let free = setup.cleanup_until_ms.filter(|until| *until > now);
            let free = free.and_then(|until| day_and_time(until, now, zone));
            let then = match &free {
                Some(at) => format!("You can turn on backup again after {at}."),
                None => "Please try again later.".into(),
            };
            (
                Body::Message(
                    format!("Your old backup is still being removed. {then}"),
                    Tone::Quiet,
                ),
                // Before that time another try only fails again.
                if free.is_some() { &[] } else { &[B::TryAgain] },
            )
        }
        State::Failed => (
            Body::Message(failure(setup.reason, here, name), Tone::Danger),
            // Another try of an account that isn't invited fails again.
            if matches!(setup.reason, Some(Reason::Unknown | Reason::NotInvited)) {
                &[]
            } else {
                &[B::TryAgain]
            },
        ),
        State::Copied => copied_parts(setup, known, here, name),
        State::On | State::Unknown => (
            message("Update Alfonso to see how this computer’s backup stands."),
            &[],
        ),
    };
    let who = if here { "this computer" } else { name };
    let title = if matches!(body, Body::Copied(_)) {
        if here {
            COPIED_TITLE_HERE.to_owned()
        } else {
            format!("{name} looks like a copy of another one")
        }
    } else {
        format!("Back up {who}")
    };
    let comes_back = [B::UseBackups, B::AskAgain, B::OwnBackup];
    let comes_back = buttons.iter().any(|button| comes_back.contains(button));
    let waiting = comes_back.then(|| waiting_backups(setup, now, zone));
    Some(Card {
        title,
        body,
        buttons,
        waiting: waiting.flatten(),
    })
}

/// "A backup from 09:14 that wasn’t uploaded yet is replaced by a new one."
fn waiting_backups(setup: &Setup, now: i64, zone: Zone) -> Option<String> {
    let waiting = setup.waiting_backups.filter(|waiting| waiting.count > 0)?;
    let newest = waiting.newest_at_ms.and_then(|at| {
        let today = zone.at(at)?.date_naive() == zone.at(now)?.date_naive();
        Some(if today {
            zone.at(at)?.format("%H:%M").to_string()
        } else {
            super::taken_at(at, now, zone)
        })
    });
    let from = |before: &str| newest.map_or_else(String::new, |at| format!("{before}{at}"));
    Some(if waiting.count == 1 {
        let from = from(" from ");
        format!("A backup{from} that wasn’t uploaded yet is replaced by a new one.")
    } else {
        let from = from(", the newest from ");
        let (many, comma) = (
            super::count(waiting.count),
            if from.is_empty() { "" } else { "," },
        );
        format!("{many} backups that weren’t uploaded yet{from}{comma} are replaced by a new one.")
    })
}

/// While it isn't known yet whether the account has backups already.
const CHECKING: &str = "Looking for your backups…";

const COPIED_TITLE_HERE: &str = "This computer looks like a copy of another one";
const COPIED_PARAGRAPH_HERE: &str = "The other one already uses this backup, so backups are paused here. Go on, and this computer gets a backup of its own. The other one keeps what it has.";
const COPIED_TRY_AGAIN_IN_A_MOMENT: &str = "You said no. You can try again in a moment.";
const COPIED_SAID_NO: &str = "You said no. Nothing changed.";
const CANNOT_CONFIRM_HERE: &str =
    "This computer can’t ask you to verify it’s you, so nothing was changed.";

/// The card of a computer that shares its backup entry with a copied one
/// (`State::Copied`), or one waiting for an answer on itself (`only_here`).
/// Only this computer's own card offers the button that calls
/// `engram.backup_join` without a computer: engram refuses that call from
/// another computer (`caller_forbidden`), so a paired computer's card says
/// where to go on instead.
fn copied_parts(setup: &Setup, known: Known, here: bool, name: &str) -> (Body, &'static [Button]) {
    if setup.state == State::WaitingForPerson {
        return (
            Body::Copied(Copied {
                heading: Some("Verify it’s you"),
                paragraph: if here {
                    "Answer the question on this computer.".into()
                } else {
                    format!("Answer the question on {name}.")
                },
                note: None,
                in_button_place: None,
            }),
            // The question can be answered with no on that computer itself.
            // Nobody has said Cancel is allowed from another computer.
            if here { &[Button::Cancel] } else { &[] },
        );
    }
    let note = if here {
        match setup.reason {
            Some(Reason::Declined) => Some(if known.decline_paused {
                COPIED_TRY_AGAIN_IN_A_MOMENT.into()
            } else {
                COPIED_SAID_NO.into()
            }),
            // engram's check on this computer alone couldn't run; when the
            // service gave a sentence naming how to set that up, it follows.
            Some(Reason::NobodyCanConfirm) => Some(
                crate::wire::projects::cannot_ask_words(
                    crate::wire::projects::presence_words(
                        crate::wire::projects::PRESENCE_UNAVAILABLE,
                    )
                    .unwrap_or(CANNOT_CONFIRM_HERE),
                    known.prompt,
                )
                .into_owned(),
            ),
            Some(Reason::TimedOut) => {
                Some("Verifying it\u{2019}s you took too long, so nothing changed.".into())
            }
            Some(Reason::Cancelled) => Some("Cancelled. Nothing changed.".into()),
            Some(Reason::Internal) => Some("It didn’t work. Try again in a minute.".into()),
            // Alfonso closed while the question was open: the card as at the
            // start, with nothing said about an error.
            _ => None,
        }
    } else {
        None
    };
    (
        Body::Copied(Copied {
            heading: None,
            paragraph: if here {
                COPIED_PARAGRAPH_HERE.into()
            } else {
                format!(
                    "The other one already uses this backup, so backups are paused on {name}. Give {name} a backup of its own there; the other one keeps what it has."
                )
            },
            note,
            in_button_place: (!here).then(|| format!("Open Alfonso on {name} to go on.")),
        }),
        if here { &[Button::OwnBackup] } else { &[] },
    )
}

/// What another computer's row says in place of its last backup while backup
/// isn't on there, and whether the row has its own [`TURN_ON_OTHER`] button.
/// A row without one opens the dialog itself, which has more to say.
pub fn row_words(setup: &Setup) -> (&'static str, bool) {
    match setup.state {
        State::Off if setup.checking => (CHECKING, false),
        State::WaitingForPerson => ("Waiting for you…", false),
        State::SettingUp => ("Setting up…", false),
        State::Failed => ("Couldn’t turn on backup", false),
        State::Removed => ("Removed from your backups", true),
        // With no other computer in the backup, nothing can be started there.
        State::KeysLost => ("Lost its backup keys", !setup.alone),
        // Paused because another computer uses its entry; its row opens the
        // dialog, which says where to go on.
        State::Copied => ("Backups are paused", false),
        // What is missing first is said in the dialog.
        _ => (BACKUP_OFF, true),
    }
}

/// What the row says while the computer has no link.
pub const ROW_UNREACHABLE: &str = "Can’t be reached right now";

/// The dialog of another computer while it has no link. What was started
/// there goes on without this app.
pub fn unreachable(name: &str) -> Card {
    Card {
        title: format!("Back up {name}"),
        body: Body::Message(format!("{name} can’t be reached right now."), Tone::Quiet),
        buttons: &[],
        waiting: None,
    }
}

/// The dialog of another computer once backup is on there.
pub fn finished(name: &str) -> Card {
    let (words, tone) = status(State::On);
    Card {
        title: format!("Back up {name}"),
        body: Body::Message(words.into(), tone),
        buttons: &[Button::Done],
        waiting: None,
    }
}

fn off_note(reason: Reason) -> Option<(&'static str, Tone)> {
    let note = match reason {
        Reason::Declined => ("You declined, so nothing changed.", Tone::Quiet),
        Reason::TimedOut => (
            "Verifying it\u{2019}s you took too long, so nothing changed.",
            Tone::Quiet,
        ),
        Reason::NobodyCanConfirm => (
            "Nothing here can check that it’s you. Set up a password or fingerprint check on the computer, or open Alfonso on your phone.",
            Tone::Danger,
        ),
        Reason::Cancelled => ("Cancelled. Nothing changed.", Tone::Quiet),
        Reason::Interrupted => (
            "The computer restarted before it was done. Nothing changed.",
            Tone::Quiet,
        ),
        _ => return None,
    };
    Some(note)
}

/// "14:20 today", or "27 December at 14:20".
fn day_and_time(ms: i64, now: i64, zone: Zone) -> Option<String> {
    let at = zone.at(ms)?;
    let time = at.format("%H:%M");
    Some(if at.date_naive() == zone.at(now)?.date_naive() {
        format!("{time} today")
    } else {
        format!("{} at {time}", at.format("%-d %B"))
    })
}

/// What the proxy set on the computer does, when that is why its backup gets
/// nowhere: nothing works until somebody changes it there.
fn proxy_trouble(reason: Option<Reason>, here: bool, name: &str) -> Option<String> {
    let there = place(here, name).0;
    Some(match reason? {
        Reason::CloudProxyUnreachable => {
            format!("Backup and Restore can’t reach the proxy that’s set on {there}.")
        }
        Reason::CloudProxyRefused => format!(
            "The proxy that’s set on {there} doesn’t let Backup and Restore reach the backup service."
        ),
        Reason::CloudProxySignIn => format!(
            "The proxy that’s set on {there} wants a sign-in that Backup and Restore doesn’t have."
        ),
        _ => return None,
    })
}

/// Why backup couldn't be turned on, on the computer it was started for.
fn failure(reason: Option<Reason>, here: bool, name: &str) -> String {
    if let Some(trouble) = proxy_trouble(reason, here, name) {
        return trouble;
    }
    let there = place(here, name).0;
    let words = match reason {
        Some(Reason::UpdateRequired) => return format!("Update CortexKit on {there} first."),
        Some(Reason::AccountNotActive) => {
            "Your account isn’t active, so backup can’t be turned on."
        }
        Some(Reason::NotInvited) => "Cloud backup isn’t open to your account yet.",
        Some(Reason::VaultUnavailable) => {
            "The Credential Vault doesn’t answer. Try again in a minute."
        }
        Some(Reason::CloudUnavailable) => {
            "CortexKit’s servers don’t answer. Try again in a minute."
        }
        _ => "Backup couldn’t be turned on.",
    };
    words.to_owned()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Case<'a> {
    Ready(Helper<'a>),
    Away,
    Unavailable,
    Pair,
}

impl<'a> Case<'a> {
    /// `helper` is a computer of `computers` that is ready, when there is one.
    fn of(computers: &[PairedComputer], helper: Option<Helper<'a>>) -> Self {
        if let Some(helper) = helper {
            Self::Ready(helper)
        } else if computers
            .iter()
            .any(|computer| computer.state == ComputerState::Away)
        {
            Self::Away
        } else if computers
            .iter()
            .any(|computer| computer.state == ComputerState::Unavailable)
        {
            Self::Unavailable
        } else {
            Self::Pair
        }
    }

    /// Pairing and the recovery key can only be used on the computer that
    /// needs them.
    fn buttons(self, here: bool) -> &'static [Button] {
        match (self, here && RECOVERY_KEY_OPENS_BACKUPS) {
            (Self::Ready(Helper { again: false, .. }), _) => &[Button::UseBackups],
            (Self::Ready(Helper { again: true, .. }), _) => &[Button::AskAgain],
            (Self::Away | Self::Unavailable, true) => &[Button::UseRecoveryKey],
            (Self::Away | Self::Unavailable, false) => &[],
            (Self::Pair, true) => &[
                Button::Pair,
                Button::UseRecoveryKey,
                Button::UnknownComputer,
            ],
            (Self::Pair, false) if here => &[Button::Pair, Button::UnknownComputer],
            (Self::Pair, false) => &[Button::UnknownComputer],
        }
    }

    /// The buttons of a computer that was in the backup before. The backups
    /// are the person's own, so none asks about a computer they don't know.
    fn buttons_back(self, here: bool) -> &'static [Button] {
        match (self, here, RECOVERY_KEY_OPENS_BACKUPS) {
            (Self::Pair, true, true) => &[Button::Pair, Button::UseRecoveryKey],
            (Self::Pair, true, false) => &[Button::Pair],
            (Self::Pair, false, _) => &[],
            _ => self.buttons(here),
        }
    }
}

/// Why a computer that was backed up isn't any more.
fn fell_out(state: State, here: bool, name: &str) -> String {
    let who = if here { "This computer" } else { name };
    match state {
        State::KeysLost => format!("{who} lost its backup keys."),
        _ => format!("{who} was removed from your backups."),
    }
}

/// "Your account already has backups from Studio, since 3 December."
fn existing(setup: &Setup, first_name: Option<&str>, now: i64, zone: Zone) -> String {
    let date = setup
        .first_computer
        .as_ref()
        .and_then(|first| first.since_ms)
        .and_then(|ms| zone.at(ms))
        .map(|at| {
            let same_year = zone.at(now).is_some_and(|today| at.year() == today.year());
            at.format(if same_year { "%-d %B" } else { "%-d %B %Y" })
                .to_string()
        });
    let since = date.map_or_else(String::new, |date| format!(", since {date}"));
    let from = first_name.unwrap_or("another computer");
    format!("Your account already has backups from {from}{since}.")
}

/// What a computer says that was in the backup before: why it fell out, and
/// what brings it back.
#[allow(clippy::too_many_arguments)]
fn comes_back(
    cause: String,
    setup: &Setup,
    computers: &[PairedComputer],
    first_name: Option<&str>,
    here: bool,
    name: &str,
    case: Case,
    now: i64,
    zone: Zone,
    can_read_everything: bool,
) -> Approval {
    let mut said = approval(
        setup,
        computers,
        first_name,
        here,
        name,
        case,
        now,
        zone,
        can_read_everything,
    );
    let (who, location) = place(here, name);
    said.paragraphs[0] = cause;
    match case {
        Case::Ready(_) => {
            said.paragraphs[1] = format!(
                "Use your backups {location} again, and {who} is backed up with them as before.{}",
                read_everything(can_read_everything)
            );
        }
        Case::Away => {
            let away: Vec<_> = computers
                .iter()
                .filter(|computer| computer.state == ComputerState::Away)
                .collect();
            said.paragraphs[1] = away_line(&away, "your backups", &location);
        }
        Case::Pair => {
            said.paragraphs[1] = format!(
                "Pair {who} with {A_COMPUTER_IN_IT} first. Both screens show a six-digit code; check that they match. Then you can use your backups {location} again."
            );
        }
        Case::Unavailable => {}
    }
    said
}

/// Whom to pair with when no paired computer is in the backup. The computer the
/// backups began on isn't named here: it may be the one that was lost, under a
/// name it had long ago, while any other in the backup helps as well.
const A_COMPUTER_IN_IT: &str = "one of your computers that backs up";

/// The computer a card is about, and where that is, inside a sentence.
fn place(here: bool, name: &str) -> (&str, String) {
    if here {
        ("this computer", "here".into())
    } else {
        (name, format!("on {name}"))
    }
}

#[allow(clippy::too_many_arguments)]
fn approval(
    setup: &Setup,
    computers: &[PairedComputer],
    first_name: Option<&str>,
    here: bool,
    name: &str,
    case: Case,
    now: i64,
    zone: Zone,
    can_read_everything: bool,
) -> Approval {
    let first = existing(setup, first_name, now, zone);
    let (who, location) = place(here, name);
    let of = |state: ComputerState| -> Vec<&PairedComputer> {
        computers
            .iter()
            .filter(|computer| computer.state == state)
            .collect()
    };
    let away = of(ComputerState::Away);
    let unavailable = of(ComputerState::Unavailable);
    let mut paragraphs = vec![first];
    match case {
        Case::Ready(_) => paragraphs.push(format!(
            "Use them {location} too, and {who} is backed up with them.{}", read_everything(can_read_everything)
        )),
        Case::Away => {
            paragraphs.push(away_line(&away, "them", &location));
            if !unavailable.is_empty() {
                paragraphs.push(unavailable_line(&unavailable));
            }
        }
        Case::Unavailable => paragraphs.push(unavailable_line(&unavailable)),
        Case::Pair => paragraphs.push(format!(
            "Pair {who} with {A_COMPUTER_IN_IT} first. Both screens show a six-digit code; check that they match. Then you can use the backups {location}."
        )),
    }
    let detail = match case {
        Case::Ready(_) => Some(
            "The storage limit stays as it is and counts for all computers in your backup.".into(),
        ),
        Case::Away => last_seen_line(&away, now, zone),
        Case::Unavailable | Case::Pair => None,
    };
    let recovery_note = (!matches!(case, Case::Ready(_))).then(|| {
        let named =
            first_name.or_else(|| (computers.len() == 1).then(|| computer_name(&computers[0])));
        let who = named.unwrap_or("that computer");
        if !RECOVERY_KEY_OPENS_BACKUPS {
            if case == Case::Pair {
                return "Are all computers of this backup gone for good? Alfonso can’t open the backups with your recovery key yet.".into();
            }
            return format!(
                "Is {who} gone for good? Alfonso can’t open its backups with your recovery key yet."
            );
        }
        let possessive = named.map_or_else(|| "That computer’s".into(), |name| format!("{name}’s"));
        format!(
            "Only if {who} is gone for good. {possessive} backups then stop until you add it again."
        )
    });
    let disagree = setup.reason == Some(Reason::ComputersDisagree);
    Approval {
        paragraphs,
        detail,
        failure: approval_failure(setup, first_name, here, name, Some(case)),
        command: (disagree && matches!(case, Case::Ready(Helper { again: true, .. })))
            .then_some(REPORT_COMMAND),
        helper: match case {
            Case::Ready(helper) => Some(format!(
                "{} hands over the backup keys.",
                named(helper.computer.name.as_deref()).unwrap_or("Another computer")
            )),
            _ => None,
        },
        recovery_note,
    }
}

fn read_everything(can_read_everything: bool) -> &'static str {
    if can_read_everything {
        " Every computer in your backup can read everything in it."
    } else {
        ""
    }
}

fn away_line(computers: &[&PairedComputer], what: &str, location: &str) -> String {
    match computers {
        [computer] => format!(
            "Turn on {} to use {what} {location}. This page goes on by itself when it’s back.",
            computer_name(computer)
        ),
        [first, second] => format!(
            "Turn on {} or {} to use {what} {location}.",
            computer_name(first),
            computer_name(second)
        ),
        _ => format!("Turn on one of your other computers to use {what} {location}."),
    }
}

/// `setup` with each computer called what every page calls it. An older
/// engram gives the first computer and the one asked without an id, and then
/// nothing here tells two with one name apart.
pub fn labelled(setup: &Setup, called: &Machines<'_>) -> Setup {
    let alone = |id: &Option<String>, name: &str| match id {
        Some(id) => called.label_by_key(id, Some(name)),
        None => called.label("", Some(name)),
    };
    let mut setup = setup.clone();
    if let Some(computers) = &mut setup.computers {
        let sent = computers.iter();
        let labels = called.list(sent.map(|one| (one.id.as_str(), one.name.as_deref())));
        for computer in computers {
            let label = labels.get(&computer.id).map(Called::label);
            computer.name = label.map(str::to_owned);
        }
    }
    if let Some(first) = &mut setup.first_computer {
        first.name = (first.name.as_deref()).and_then(|name| alone(&first.fingerprint, name));
    }
    // An empty name says that somebody is asked, on a computer without one.
    if let Some(asked) = &mut setup.waiting_for
        && let Some(label) = alone(&setup.waiting_for_id, asked)
    {
        *asked = label;
    }
    setup
}

/// A name the person can read, or none for a blank one.
pub(super) fn named(name: Option<&str>) -> Option<&str> {
    name.filter(|name| !name.trim().is_empty())
}

fn unavailable_line(computers: &[&PairedComputer]) -> String {
    match computers {
        [computer] => {
            let name = computer_name(computer);
            format!(
                "{name} is on, but it can’t share its backups yet. Update CortexKit on {name}, then this page goes on by itself."
            )
        }
        _ => "Your other computers are on, but they can’t share their backups yet. Update CortexKit on one of them, then this page goes on by itself.".into(),
    }
}

fn computer_name(computer: &PairedComputer) -> &str {
    named(computer.name.as_deref()).unwrap_or("that computer")
}

fn last_seen_line(computers: &[&PairedComputer], now: i64, zone: Zone) -> Option<String> {
    let latest = computers
        .iter()
        .filter(|computer| computer.last_seen_ms.is_some())
        .max_by_key(|computer| computer.last_seen_ms)?;
    let seen = last_seen(latest.last_seen_ms?, now, zone)?;
    Some(if computers.len() == 1 {
        format!("Last seen {seen}.")
    } else {
        format!("{} was last seen {seen}.", computer_name(latest))
    })
}

fn last_seen(ms: i64, now: i64, zone: Zone) -> Option<String> {
    let at = zone.at(ms)?;
    let today = zone.at(now)?;
    let days = (today.date_naive() - at.date_naive()).num_days();
    if days == 0 || days == 1 {
        // The backup list already words these two calendar days with a time.
        Some(super::last_backup(ms, now, zone))
    } else {
        Some(format!(
            "on {}",
            at.format(if at.year() == today.year() {
                "%-d %B"
            } else {
                "%-d %B %Y"
            })
        ))
    }
}

/// Why the last try changed nothing. `case` is none while the list of the
/// account's computers isn't known.
fn approval_failure(
    setup: &Setup,
    first_name: Option<&str>,
    here: bool,
    name: &str,
    case: Option<Case>,
) -> Option<String> {
    let computers = setup.computers.as_deref().unwrap_or_default();
    let words = match setup.reason {
        Some(Reason::Declined) => "You declined, so nothing changed.".into(),
        Some(Reason::TimedOut) => "Verifying it\u{2019}s you took too long, so nothing changed.".into(),
        Some(Reason::Cancelled) => "Cancelled. Nothing changed.".into(),
        Some(Reason::ComputersDisagree) => {
            let what =
                "These two computers know different histories of your account, so nothing was changed.";
            match case {
                Some(Case::Ready(Helper { again: false, .. })) => {
                    format!("{what} Try another computer.")
                }
                Some(Case::Ready(Helper { again: true, .. })) => {
                    format!("{what} Run {REPORT_COMMAND} to report it.")
                }
                // The page says what has to come first.
                _ => what.into(),
            }
        }
        // Without any computer, the page already asks to pair one.
        Some(Reason::NotPaired) if case != Some(Case::Pair) => format!(
            "The other computer is no longer paired with {}. Nothing changed.",
            place(here, name).0
        ),
        // It is the other computer whose version can't let one in.
        Some(Reason::UpdateRequired) => "Update CortexKit on the other computer first.".into(),
        Some(Reason::ComputerAway) if !matches!(case, Some(Case::Ready(_))) => {
            let name = named(setup.waiting_for.as_deref())
                .or(first_name)
                .or_else(|| (computers.len() == 1).then(|| computer_name(&computers[0])))
                .unwrap_or("That computer");
            format!("{name} isn’t answering right now. Nothing changed.")
        }
        Some(Reason::NobodyCanConfirm) => (
            "Nothing here can check that it’s you. Set up a password or fingerprint check on the computer, or open Alfonso on your phone."
        ).into(),
        Some(Reason::Interrupted) => {
            "The computer restarted before it was done. Nothing changed.".into()
        }
        Some(
            reason @ (Reason::AccountNotActive
            | Reason::VaultUnavailable
            | Reason::CloudUnavailable
            | Reason::CloudProxyUnreachable
            | Reason::CloudProxyRefused
            | Reason::CloudProxySignIn
            | Reason::Internal
            | Reason::Unknown),
        ) => failure(Some(reason), here, name),
        _ => return None,
    };
    Some(words)
}

fn join_deadline(ms: i64, now: i64, zone: Zone) -> Option<String> {
    let at = zone.at(ms)?;
    let today = zone.at(now)?;
    let day = if at.date_naive() == today.date_naive() {
        "today"
    } else {
        "tomorrow"
    };
    Some(format!(
        "You can answer until {day} at {}.",
        at.format("%H:%M")
    ))
}

#[cfg(test)]
#[path = "setup_tests.rs"]
mod tests;
