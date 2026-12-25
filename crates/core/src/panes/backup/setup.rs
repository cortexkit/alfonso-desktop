//! What the Backup & Restore place says and offers while backup is being set up.

use super::Tone;
use crate::{clock::Zone, model::money};
use chrono::Datelike;

pub use crate::wire::backup::setup::{
    ComputerState, First, Offer, PairedComputer, Reason, Setup, Start, State,
};

pub const INTRO: [&str; 3] = [
    "Your Fonsos and their chats, memories, boards and settings, and your saved sign-ins and keys.",
    "Chats are backed up every few minutes, everything else once a day. Project files aren’t included.",
    "Everything is encrypted before it leaves the computer. Only the computers you add and your recovery key can open it.",
];
pub const STORAGE_LIMIT: &str = "Storage limit";
pub const AT_LIMIT: &str = "At the limit, new backups stop until you raise it. Nothing is deleted.";
pub const BACKUP_OFF: &str = "Backup is off";
pub const TURN_ON_OTHER: &str = "Turn on…";
/// The list of the account's other computers isn't known yet.
pub const LOOKING: &str = "Looking for your other computers…";
/// Whether the app offers to turn backup on, here and on paired computers.
/// Switched off: not offered yet, so the place is as it was before Backup
/// and Restore could be turned on from an app.
const OFFERED: bool = false;

/// [`OFFERED`], and always in tests.
pub fn offered() -> bool {
    OFFERED || cfg!(any(test, feature = "test-support"))
}

/// Whether the app can open the account's backups with the recovery key on a
/// computer that has lost all others. Until it can, the card says so where
/// the button for it would stand.
const RECOVERY_KEY_OPENS_BACKUPS: bool = false;
/// Follows each promise of what the recovery key will open.
pub(super) const NOT_YET: &str = if RECOVERY_KEY_OPENS_BACKUPS {
    ""
} else {
    " Alfonso can’t do that yet."
};
pub const UNKNOWN_COMPUTER_NOTE: &str = "That computer could read the backups of every computer that joins it. Don’t join. Write to us, and we remove that backup.";

/// The line under the place's title while backup is off or being turned on.
pub fn status(state: State) -> (&'static str, Tone) {
    match state {
        State::WaitingForPerson | State::SettingUp => ("Turning on backup", Tone::Quiet),
        State::On => ("Backup is on. The first backup is running.", Tone::Ok),
        _ => (BACKUP_OFF, Tone::Quiet),
    }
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
}

impl Button {
    pub fn label(self, name: Option<&str>) -> String {
        match self {
            Self::TurnOn => "Turn on backup".into(),
            Self::UseBackups => "Use these backups".into(),
            Self::Pair => format!(
                "Pair with {}…",
                name.filter(|name| !name.trim().is_empty())
                    .unwrap_or("your other computer")
            ),
            Self::Cancel => "Cancel".into(),
            Self::AskAgain | Self::TryAgain => "Try again".into(),
            Self::SignIn => "Sign in…".into(),
            Self::CreateRecoveryKey => "Create recovery key…".into(),
            Self::UseRecoveryKey => "Use my recovery key…".into(),
            Self::UnknownComputer => "I don’t know this computer".into(),
            Self::Done => "Done".into(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Body {
    Storage {
        price: Option<String>,
        note: Option<(&'static str, Tone)>,
    },
    Waiting {
        heading: &'static str,
        line: String,
        until: Option<String>,
    },
    Running {
        heading: String,
        line: &'static str,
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
}

/// What this app remembers of a computer's setup beside what engram last said.
#[derive(Clone, Copy, Debug, Default)]
pub struct Known<'a> {
    /// The person was asked to confirm the attempt that runs.
    pub asked_person: bool,
    /// The computers whose history didn't fit this one's, by id, the one
    /// asked longest ago first.
    pub disagreed: &'a [String],
    /// The computer named by an attempt whose answer was lost. Another press
    /// is the same attempt only if it names the same one.
    pub asking: Option<&'a str>,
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

pub fn card(
    setup: &Setup,
    known: Known,
    here: bool,
    name: &str,
    limit: Limit,
    now: i64,
    zone: Zone,
) -> Option<Card> {
    use Button as B;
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
                price: setup.offer.as_ref().map(|offer| price(offer, limit)),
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
                    "Create your recovery key{place} first. It will open your backups on a new computer, even if you lose every other one.{NOT_YET}"
                )),
                if here { &[B::CreateRecoveryKey] } else { &[] },
            )
        }
        State::WaitingForPerson => (
            Body::Waiting {
                heading: "Verify it’s you",
                // With no other computer to ask, the one that turns its
                // backup on asks the person itself.
                line: match waiting_name {
                    Some(name) => format!("Confirm on {name}, or in Alfonso on your phone."),
                    None if here => "Confirm on this computer.".into(),
                    None => format!("Confirm on {name}."),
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
                line: "Turn it on again, and this goes on by itself.",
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
                line: "It’s locked or still starting. This goes on by itself once it answers.",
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
                line: "This takes less than a minute.",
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
                        setup, computers, first_name, here, name, case, now, zone,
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
                    "{} No other computer has them. Your recovery key will open your backups.{NOT_YET}",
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
                            cause, setup, computers, first_name, here, name, case, now, zone,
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
            let free = free.and_then(|until| cleanup_end(until, now, zone));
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
            Body::Message(failure(setup.reason).into(), Tone::Danger),
            if setup.reason == Some(Reason::Unknown) {
                &[]
            } else {
                &[B::TryAgain]
            },
        ),
        State::On | State::Unknown => (
            message("Update Alfonso to see how this computer’s backup stands."),
            &[],
        ),
    };
    let who = if here { "this computer" } else { name };
    Some(Card {
        title: format!("Back up {who}"),
        body,
        buttons,
    })
}

/// While it isn't known yet whether the account has backups already.
const CHECKING: &str = "Looking for your backups…";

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
    }
}

/// The dialog of another computer once backup is on there.
pub fn finished(name: &str) -> Card {
    let (words, tone) = status(State::On);
    Card {
        title: format!("Back up {name}"),
        body: Body::Message(words.into(), tone),
        buttons: &[Button::Done],
    }
}

/// Under the storage limit's own line: what the recovery key is for.
pub fn recovery_key_line() -> String {
    format!(
        "Your recovery key will open your backups on a new computer, even if you lose every other one.{NOT_YET}"
    )
}

fn price(offer: &Offer, limit: Limit) -> String {
    let full = money(
        &offer.currency,
        offer.storage_per_gb_month_nanos.saturating_mul(limit.gb()),
    );
    let mut line = format!(
        "Storing a full {} costs about {full} a month. Backing up and restoring also use some credit.",
        limit.label()
    );
    if let Some(credit) = offer.credit_nanos {
        line.push_str(&format!(" You have {}.", money(&offer.currency, credit)));
    }
    line
}

fn off_note(reason: Reason) -> Option<(&'static str, Tone)> {
    let note = match reason {
        Reason::Declined => ("You declined, so nothing changed.", Tone::Quiet),
        Reason::TimedOut => ("Nobody confirmed in time, so nothing changed.", Tone::Quiet),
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

/// The day and time at which a deleted backup is gone.
fn cleanup_end(ms: i64, now: i64, zone: Zone) -> Option<String> {
    let at = zone.at(ms)?;
    let time = at.format("%H:%M");
    Some(if at.date_naive() == zone.at(now)?.date_naive() {
        format!("{time} today")
    } else {
        format!("{} at {time}", at.format("%-d %B"))
    })
}

fn failure(reason: Option<Reason>) -> &'static str {
    match reason {
        Some(Reason::UpdateRequired) => "Update CortexKit on this computer first.",
        Some(Reason::AccountNotActive) => {
            "Your account isn’t active, so backup can’t be turned on."
        }
        Some(Reason::VaultUnavailable) => {
            "The Credential Vault doesn’t answer. Try again in a minute."
        }
        Some(Reason::CloudUnavailable) => {
            "CortexKit’s servers don’t answer. Try again in a minute."
        }
        _ => "Backup couldn’t be turned on.",
    }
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
) -> Approval {
    let mut said = approval(setup, computers, first_name, here, name, case, now, zone);
    let (who, location) = place(here, name);
    said.paragraphs[0] = cause;
    match case {
        Case::Ready(_) => {
            said.paragraphs[1] = format!(
                "Use your backups {location} again, and {who} is backed up with them as before. Every computer in your backup can read everything in it."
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
            let from = first_name.unwrap_or("a computer that is in your backup");
            said.paragraphs[1] = format!(
                "Pair {who} with {from} first. Both screens show a six-digit code; check that they match. Then you can use your backups {location} again."
            );
        }
        Case::Unavailable => {}
    }
    said
}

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
) -> Approval {
    let from = first_name.unwrap_or("another computer");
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
            "Use them {location} too, and {who} is backed up with them. Every computer in your backup can read everything in it."
        )),
        Case::Away => {
            paragraphs.push(away_line(&away, "them", &location));
            if !unavailable.is_empty() {
                paragraphs.push(unavailable_line(&unavailable));
            }
        }
        Case::Unavailable => paragraphs.push(unavailable_line(&unavailable)),
        Case::Pair => paragraphs.push(format!(
            "Pair {who} with {from} first. Both screens show a six-digit code; check that they match. Then you can use its backups {location}."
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
        Some(Reason::TimedOut) => "Nobody confirmed in time, so nothing changed.".into(),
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
            | Reason::Internal
            | Reason::Unknown),
        ) => failure(Some(reason)).into(),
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
