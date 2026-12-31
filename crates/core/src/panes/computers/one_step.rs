//! Pairing in one step: this app, or a phone or app paired with this
//! computer, is paired with several of this computer's computers at once.
//! This computer asks its person once, with its own Touch ID or password
//! prompt, naming every computer; nobody compares a code by eye.
//!
//! These rules turn what Callosum and the account library report into the
//! card the Computers pane draws: its title and words, one line for each
//! computer, a red notice for a connection that didn't check out, and the
//! buttons with their keys.

use crate::panes::computer_check::VERIFY_MID;
use crate::wire::computers::{Computers, Device};
use crate::wire::remote_pairing::Class;
use crate::wire::remote_pairing_batch::{
    Batch, Code, Failure, Outcome, Refusal, Reply, Snapshot, State, Target, TargetState,
    WriteStatus,
};

#[cfg(test)]
mod tests;

/// Whether this app may pair itself with this computer's computers in one
/// step through this computer's own Callosum. Switched off: the app doesn't
/// offer it yet.
pub const SAME_COMPUTER_ONE_STEP: bool = false;

/// Where the one-step card may be offered on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    /// On the card under the computer list, for this app itself.
    pub this_app: bool,
    /// In an opened phone's or app's row, for that device.
    pub devices: bool,
}

impl Offered {
    /// What a computer offers. A Linux daemon never marks an app's
    /// connection, and Callosum there has no Touch ID or password prompt to
    /// show, so Linux offers neither and pairs one computer at a time.
    pub fn here(linux: bool) -> Self {
        Self {
            this_app: SAME_COMPUTER_ONE_STEP && !linux,
            devices: !linux,
        }
    }
}

/// Who is being paired.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who<'a> {
    /// This app itself.
    ThisApp,
    /// A phone or app paired with this computer, by its name.
    Device { name: &'a str, class: Class },
}

impl Who<'_> {
    fn class(self) -> Class {
        match self {
            Self::ThisApp => Class::App,
            Self::Device { class, .. } => class,
        }
    }

    /// How the card names who is paired inside a sentence.
    fn name(self) -> String {
        match self {
            Self::ThisApp => "this app".into(),
            Self::Device { name, .. } => name.into(),
        }
    }
}

/// The words for what a computer may let this one add: "apps" and the
/// switch "Add desktop apps", or "phones" and "Add phones".
fn kind(class: Class) -> (&'static str, &'static str) {
    match class {
        Class::App => ("apps", "Add desktop apps"),
        Class::Phone => ("phones", "Add phones"),
    }
}

/// How one computer stands, in the card's terms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    Waiting,
    Pairing,
    Paired,
    /// It was already paired, so it was left out of this batch.
    AlreadyPaired,
    /// It doesn't let this computer add devices of this kind for it.
    NotAllowed,
    /// Its answer was lost. `check` is the action that asks again without
    /// pairing again, when one can.
    NoAnswer {
        check: Option<Action>,
    },
    /// Its connection didn't match what the device saw.
    Intercepted,
    /// The device's copy of the account list doesn't show its key, so the
    /// device left it out. `offered` is the name this computer gave it,
    /// which is only this computer's claim.
    LeftOut {
        offered: Option<String>,
    },
    /// The person left it out on the device.
    NotChosen,
    Unreachable,
    Busy,
    Expired,
    Cancelled,
    Failed,
}

impl Standing {
    fn paired(&self) -> bool {
        matches!(self, Self::Paired | Self::AlreadyPaired)
    }

    fn ended(&self) -> bool {
        !matches!(self, Self::Waiting | Self::Pairing)
    }
}

/// One computer on the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Computer {
    /// Its name in the list this app trusts for it; none when that list
    /// doesn't show its key.
    pub name: Option<String>,
    /// The first 8 hex characters of its key fingerprint.
    pub short_fp: String,
    pub standing: Standing,
}

/// A computer that pairing with all of them leaves out, as Connected Devices
/// says before anybody pressed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOut {
    pub fingerprint: String,
    /// Which computer it is, why, and what helps, in one sentence.
    pub words: String,
}

/// Whether the phone or app `device` still has to be paired with `computer`,
/// one of this computer's computers: it isn't there among those that this
/// computer confirmed for it.
fn lacks(computer: &Device, device: &str) -> bool {
    computer.class == "computer"
        && computer
            .remote_pairing
            .as_ref()
            .is_none_or(|held| !held.confirmed_devices.iter().any(|id| id == device))
}

/// How many computers one press pairs the phone or app `device` with. One
/// that is left out doesn't count.
pub fn others(held: &Computers, device: &str) -> usize {
    held.inventory.as_ref().map_or(0, |inventory| {
        inventory
            .devices
            .iter()
            .filter(|computer| lacks(computer, device) && computer.batch_left_out.is_none())
            .count()
    })
}

/// The computers that such a press leaves out, by name. `device` is the phone
/// or app that is paired, none for this app itself.
pub fn left_out(held: &Computers, device: Option<&str>) -> Vec<LeftOut> {
    let Some(inventory) = &held.inventory else {
        return Vec::new();
    };
    let wanted = |computer: &&Device| match device {
        Some(device) => lacks(computer, device),
        None => computer.class == "computer",
    };
    let mut rows: Vec<_> = inventory
        .devices
        .iter()
        .filter(wanted)
        .filter_map(|computer| {
            let why = computer.batch_left_out.as_deref()?;
            Some((super::called(held, &computer.fingerprint), why, computer))
        })
        .collect();
    rows.sort_by_cached_key(|(name, _, computer)| {
        (name.to_lowercase(), computer.fingerprint.clone())
    });
    rows.into_iter()
        .map(|(name, why, computer)| LeftOut {
            fingerprint: computer.fingerprint.clone(),
            words: match why {
                "older_version" => format!("{name} needs a newer CortexKit first"),
                "too_many" => {
                    format!("One question covers 16 computers. Pair {name} afterwards.")
                }
                _ => format!("{name} is left out."),
            },
        })
        .collect()
}

/// The step the card shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// Nothing under way: the card offers the step for `others` computers.
    Rest {
        others: usize,
        /// The name of this app’s only target, if there is just one.
        name: Option<String>,
    },
    /// The step ended with nothing paired, for this reason, and is offered again.
    Again(Again),
    /// This computer shows its prompt; nothing has gone to any computer.
    Confirming,
    /// The device has the list and waits for its person to accept it.
    Accepting,
    Pairing,
    Ended,
}

/// Why nothing was paired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Again {
    /// The person didn't confirm on this computer.
    NotConfirmed,
    /// The device's person didn't accept the list.
    NotAccepted,
    Cancelled,
    /// Callosum refused the open, or its answer didn't arrive.
    Refused(Failure),
}

/// The emphasis of a line or a computer's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Soft,
    Good,
    Danger,
    Warning,
}

/// The mark at the start of a computer's line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Clock,
    Spinner,
    Check,
    /// Not paired, for an ordinary reason.
    Notice,
    /// Not paired because the connection didn't check out.
    Alarm,
    /// Left out with a warning.
    Warning,
}

/// What a button or key asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Open a batch: this computer then asks its person once.
    PairAll,
    /// Cancel the batch: the computers not yet paired stop.
    Cancel,
    /// Put the card away. Nothing is sent.
    Done,
    /// Read the batch's state again from this computer. Nothing is sent to
    /// any computer.
    Recheck,
    /// Ask this app's account library how pairing with the computer with
    /// this key ended. Nothing is paired again.
    Check(String),
}

impl Action {
    /// The key that does the same as the button.
    pub fn key(&self) -> &'static str {
        match self {
            Self::PairAll => "p",
            Self::Cancel => "c",
            Self::Done => "enter",
            Self::Recheck | Self::Check(_) => "r",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Primary,
    Plain,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub action: Action,
    pub look: Look,
    /// Whether a key chip names its key beside it.
    pub chip: bool,
}

/// One computer's line on the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub mark: Mark,
    pub name: String,
    /// The short fingerprint in two groups of four, as "1a2b 3c4d".
    pub fingerprint: String,
    pub state: &'static str,
    pub tone: Tone,
    /// Why it wasn't paired, under the name.
    pub detail: Option<(String, Tone)>,
    /// Asks again how it ended, beside its state.
    pub check: Option<Action>,
}

/// Everything the card shows, top to bottom.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub words: Option<String>,
    /// A notice for each connection that didn't check out.
    pub alarms: Vec<String>,
    pub rows: Vec<Row>,
    /// Under those, greyed: the computers that don't take part, a sentence
    /// each.
    pub left_out: Vec<String>,
    /// A line under the computers, about what each one gives.
    pub note: Option<String>,
    /// Why updates stopped, when they stopped before the end.
    pub problem: Option<String>,
    pub buttons: Vec<Button>,
}

/// The two groups of four a short fingerprint shows as.
pub fn grouped(short_fp: &str) -> String {
    match (short_fp.get(..4), short_fp.get(4..8)) {
        (Some(first), Some(second)) => format!("{first} {second}"),
        _ => short_fp.into(),
    }
}

fn button(label: &'static str, action: Action, look: Look, chip: bool) -> Button {
    Button {
        label,
        action,
        look,
        chip,
    }
}

/// The pair button's words.
pub fn pair_label(who: Who<'_>) -> &'static str {
    match who {
        Who::ThisApp => "Pair with your computers",
        Who::Device { .. } => "Pair with your other computers",
    }
}

/// "for all 3 computers", "for both computers", "for one computer".
fn for_all(count: usize) -> String {
    match count {
        1 => "for one computer".into(),
        2 => "for both computers".into(),
        n => format!("for all {n} computers"),
    }
}

/// "all 3 computers", "both computers", "the computer".
fn the_computers(count: usize) -> String {
    match count {
        1 => "the computer".into(),
        2 => "both computers".into(),
        n => format!("all {n} computers"),
    }
}

/// The words for why nothing was paired, after "Nothing was paired."
fn again_words(here: &str, who: Who<'_>, again: &Again) -> String {
    match again {
        Again::NotConfirmed => {
            "Verifying it’s you didn’t complete, so nothing went to your computers.".into()
        }
        Again::NotAccepted => format!(
            "{} didn’t accept the list, so nothing went to your computers.",
            who.name()
        ),
        Again::Cancelled => "Pairing was cancelled before any computer was paired.".into(),
        Again::Refused(failure) => refusal_words(here, who, failure),
    }
}

/// Why opening the batch didn't go through, in the app's words.
pub fn refusal_words(here: &str, who: Who<'_>, failure: &Failure) -> String {
    let name = who.name();
    match failure {
        Failure::Refused(refusal) => match refusal {
            Refusal::Unconfirmed(sentence) => sentence.clone(),
            Refusal::TypedConfirmationRequired => {
                format!("{here} can’t ask you to {VERIFY_MID}, so nothing went to your computers.")
            }
            Refusal::Busy => {
                format!("Another pairing is under way on {here}. Try again when it ends.")
            }
            Refusal::NotPaired => format!("{name} isn’t paired with {here} any more."),
            Refusal::NotAccountDevice => {
                format!(
                    "{name} isn’t in your account, so {here} can’t pair it with your computers."
                )
            }
            Refusal::DeviceUnavailable => {
                format!("{name} isn’t connected to {here} right now. Try again when it is.")
            }
            Refusal::ClassNotAllowed => {
                format!(
                    "{here} doesn’t pair {} with its computers this way.",
                    kind(who.class()).0
                )
            }
            Refusal::LimitsUnsupported => {
                format!(
                    "{module} on {here} can’t pair several computers at once yet.",
                    module = crate::module_names::CALLOSUM
                )
            }
            Refusal::NotAuthorized => concat!(
                crate::module_name!(CALLOSUM),
                " takes this only from an app on this computer."
            )
            .into(),
            Refusal::NotFound => "That pairing has already ended.".into(),
            Refusal::PeerUnreachable { .. } => {
                format!("The other computer can’t be reached from {here} right now.")
            }
            Refusal::BadRequest
            | Refusal::ConfirmationStale
            | Refusal::PromptTooLong
            | Refusal::Other(_) => {
                let code = match refusal {
                    Refusal::Other(code) => code.trim_start_matches("fed_").replace('_', " "),
                    Refusal::BadRequest => "bad request".into(),
                    Refusal::ConfirmationStale => "confirmation stale".into(),
                    _ => "prompt too long".into(),
                };
                format!(
                    "{module} refused it ({code}).",
                    module = crate::module_names::CALLOSUM
                )
            }
        },
        Failure::Unavailable => concat!(
            crate::module_name!(CALLOSUM),
            " can’t be reached right now."
        )
        .into(),
        Failure::Unreadable => concat!(
            crate::module_name!(CALLOSUM),
            " sent an answer this app can’t read."
        )
        .into(),
        Failure::OutcomeUnknown => {
            format!("No answer came back from {here}. Pairing may have started there.")
        }
        Failure::WatchEnded => "Updates stopped before pairing finished.".into(),
    }
}

fn row(here: &str, who: Who<'_>, computer: &Computer) -> Row {
    use Standing as S;
    let fingerprint = grouped(&computer.short_fp);
    let named = computer.name.clone();
    let name = named.clone().unwrap_or_else(|| "Unknown computer".into());
    let t = &name;
    let not_paired = |detail: String| {
        (
            Mark::Notice,
            "Not paired",
            Tone::Soft,
            Some((detail, Tone::Soft)),
            None,
        )
    };
    let (mark, state, tone, detail, check) = match &computer.standing {
        S::Waiting => (Mark::Clock, "Waiting", Tone::Soft, None, None),
        S::Pairing => (Mark::Spinner, "Pairing…", Tone::Soft, None, None),
        S::Paired => (Mark::Check, "Paired", Tone::Good, None, None),
        S::AlreadyPaired => (Mark::Check, "Already paired", Tone::Good, None, None),
        S::NotAllowed => {
            let (kind, switch) = kind(who.class());
            not_paired(format!(
                "{t} doesn’t let {here} add {kind} for it. On {t}, turn on “{switch}” for \
                 {here} in Computers, then try again."
            ))
        }
        S::NoAnswer { check } => (
            Mark::Notice,
            "No answer",
            Tone::Soft,
            Some((format!("{t}’s answer didn’t arrive."), Tone::Soft)),
            check.clone(),
        ),
        S::Intercepted => (
            Mark::Alarm,
            "Not paired",
            Tone::Soft,
            Some((
                format!("Its connection didn’t match what {} saw.", who.name()),
                Tone::Danger,
            )),
            None,
        ),
        S::LeftOut { offered } => {
            let detail = match who {
                // Only this computer named it: the name is its claim.
                Who::ThisApp => {
                    let key = format!("key {fingerprint}");
                    let what = match offered {
                        Some(offered) => format!("“{offered}” ({key})"),
                        None => format!("a computer ({key})"),
                    };
                    format!(
                        "{here} offered {what}, but your account’s list doesn’t show that key, \
                         so it was left out."
                    )
                }
                Who::Device { name: device, .. } => format!(
                    "{device} left it out: its copy of your account’s list doesn’t show that \
                     computer’s key."
                ),
            };
            (
                Mark::Warning,
                "Left out",
                Tone::Soft,
                Some((detail, Tone::Warning)),
                None,
            )
        }
        S::NotChosen => not_paired(format!("It was left out on {}.", who.name())),
        S::Unreachable => not_paired(format!(
            "{t} couldn’t be reached for this. Try again when it’s connected."
        )),
        S::Busy => not_paired(format!(
            "{t} is busy with another pairing. Try again later."
        )),
        S::Expired => not_paired("The time to finish pairing ran out.".into()),
        S::Cancelled => not_paired("Cancelled before it was paired.".into()),
        S::Failed => not_paired(format!("Pairing with {t} didn’t finish.")),
    };
    Row {
        mark,
        name,
        fingerprint,
        state,
        tone,
        detail,
        check,
    }
}

/// Why the app itself wasn't paired with the computer `name`, whose key's
/// fingerprint starts with `short_fp`, in the words its line on the card
/// shows, and whether they warn of something between the computers. None
/// unless it ended without pairing.
pub(super) fn unpaired_words(
    here: &str,
    name: &str,
    short_fp: &str,
    standing: &Standing,
) -> Option<(String, bool)> {
    if standing.paired() || !standing.ended() {
        return None;
    }
    let computer = Computer {
        name: Some(name.into()),
        short_fp: short_fp.into(),
        standing: standing.clone(),
    };
    let (words, tone) = row(here, Who::ThisApp, &computer).detail?;
    Some((words, tone == Tone::Danger))
}

/// The note under the computers while this computer asks: what each
/// computer gives.
fn gives(who: Who<'_>) -> String {
    match who {
        Who::ThisApp => {
            "Each gives this app what a desktop app may do there. A desktop app never uses \
             the vault."
                .into()
        }
        Who::Device {
            name,
            class: Class::Phone,
        } => format!(
            "Each computer gives {name} its standard phone access. Using the vault there \
             still waits until you verify it\u{2019}s you on that computer."
        ),
        Who::Device {
            name,
            class: Class::App,
        } => format!(
            "Each computer gives {name} what a desktop app may do there. A desktop app never \
             uses the vault."
        ),
    }
}

/// The card for `who` at `step`, with `computers` in the order this
/// computer listed them, and those `left_out`. `cancelling` while a cancel
/// waits for its answer; `problem` when updates stopped before the end.
pub fn card(
    here: &str,
    who: Who<'_>,
    step: &Step,
    computers: &[Computer],
    left_out: &[LeftOut],
    cancelling: bool,
    problem: Option<&Failure>,
) -> Card {
    let count = computers.len();
    let pair = || button(pair_label(who), Action::PairAll, Look::Primary, true);
    let cancel = || {
        button(
            if cancelling {
                "Cancelling…"
            } else {
                "Cancel"
            },
            Action::Cancel,
            Look::Plain,
            true,
        )
    };
    let rows = || computers.iter().map(|c| row(here, who, c)).collect();
    let mut card = Card {
        title: String::new(),
        words: None,
        alarms: Vec::new(),
        rows: Vec::new(),
        // One that takes part after all, since the press, isn't also out.
        left_out: left_out
            .iter()
            .filter(|out| {
                !computers
                    .iter()
                    .any(|held| out.fingerprint.starts_with(&held.short_fp))
            })
            .map(|out| out.words.clone())
            .collect(),
        note: None,
        problem: None,
        buttons: Vec::new(),
    };
    match step {
        Step::Rest { others, name } => {
            let others = *others;
            let (title, words) = match who {
                Who::ThisApp => (
                    super::desktop::unopened_chats(name.as_deref().filter(|_| others == 1)),
                    if others == 1 {
                        format!(
                            "Pair it with your other computer to see its chats, permissions and \
                             settings too. {here} confirms it for you."
                        )
                    } else {
                        format!(
                            "Pair it with your {others} other computers to see theirs too. \
                             {here} confirms them all at once."
                        )
                    },
                ),
                Who::Device { name, class } => {
                    let shows = match class {
                        Class::Phone => "your phone shows",
                        Class::App => "the app shows",
                    };
                    (
                        format!("{name} works only with {here}."),
                        if others == 1 {
                            format!(
                                "Pair it with your other computer too. {here} confirms it, \
                                 and {shows} it for you to accept."
                            )
                        } else {
                            format!(
                                "Pair it with your {others} other computers too. {here} \
                                 confirms them all at once, and {shows} the list for you to \
                                 accept."
                            )
                        },
                    )
                }
            };
            card.title = title;
            // With every other computer left out there is nothing to press.
            if others > 0 {
                card.words = Some(words);
                card.buttons = vec![pair()];
            }
        }
        Step::Again(again) => {
            card.title = "Nothing was paired.".into();
            card.words = Some(again_words(here, who, again));
            card.buttons = vec![pair()];
        }
        Step::Confirming => {
            card.title = format!("Verify it\u{2019}s you on {here}");
            card.words = Some(match count {
                0 => format!(
                    "{here} asks you to {VERIFY_MID} once. Nothing is sent to your \
                     computers before that."
                ),
                1 => format!(
                    "{here} asks you to {VERIFY_MID} once, {}. Nothing is sent to \
                     it before that.",
                    for_all(count)
                ),
                _ => format!(
                    "{here} asks you to {VERIFY_MID} once, {}. Nothing is sent to \
                     them before that.",
                    for_all(count)
                ),
            });
            card.rows = rows();
            card.note = Some(gives(who));
        }
        Step::Accepting => {
            card.title = format!("Accept on {}", who.name());
            card.words = Some(match who {
                Who::Device {
                    class: Class::Phone,
                    ..
                } => format!(
                    "Your phone lists {}. Tap Accept there to go on.",
                    the_computers(count)
                ),
                _ => format!(
                    "{} lists {}. Accept there to go on.",
                    who.name(),
                    the_computers(count)
                ),
            });
            card.rows = rows();
            card.buttons = vec![cancel()];
        }
        Step::Pairing => {
            card.title = match who {
                Who::ThisApp => "Pairing with your computers".into(),
                Who::Device { name, .. } => format!("Pairing {name} with your other computers"),
            };
            card.words = Some(format!("{here} checks each connection for you."));
            card.rows = rows();
            card.buttons = vec![cancel()];
        }
        Step::Ended => {
            let paired = computers.iter().filter(|c| c.standing.paired()).count();
            let all = paired == count && count > 0;
            card.title = match (who, all) {
                (Who::ThisApp, true) if count == 1 => "Paired with your other computer".into(),
                (Who::ThisApp, true) => format!("Paired with your {count} computers"),
                (Who::ThisApp, false) => format!("Paired with {paired} of {count} computers"),
                (Who::Device { name, .. }, true) if count == 1 => {
                    format!("{name} is paired with your other computer")
                }
                (Who::Device { name, .. }, true) => {
                    format!("{name} is paired with your {count} other computers")
                }
                (Who::Device { name, .. }, false) => {
                    format!("{name} is paired with {paired} of {count} computers")
                }
            };
            card.words = all.then(|| match who {
                Who::ThisApp if count == 1 => "Its Fonsos now show in this app.".into(),
                Who::ThisApp => "Their Fonsos now show in this app.".into(),
                Who::Device { class, .. } => format!(
                    "Its Fonsos on {} now show {}.",
                    if count == 1 {
                        "that computer"
                    } else {
                        "those computers"
                    },
                    match class {
                        Class::Phone => "on the phone",
                        Class::App => "in that app",
                    }
                ),
            });
            card.alarms = computers
                .iter()
                .filter(|c| c.standing == Standing::Intercepted)
                .map(|c| {
                    format!(
                        "The connection to {} may have been intercepted. It wasn’t paired. \
                         Don’t pair with it until you know why.",
                        c.name.as_deref().unwrap_or("a computer")
                    )
                })
                .collect();
            card.rows = rows();
            card.buttons = vec![button("Done", Action::Done, Look::Primary, false)];
        }
    }
    if let Some(failure) = problem
        && !matches!(step, Step::Ended | Step::Again(_) | Step::Rest { .. })
    {
        card.problem = Some(refusal_words(here, who, failure));
        card.buttons
            .push(button("Check again", Action::Recheck, Look::Plain, false));
    }
    card
}

/// A computer's standing from this computer's report. `ended` once the
/// batch is over: a computer still waiting then was cancelled.
pub fn standing(state: TargetState, ended: bool) -> Standing {
    use Standing as S;
    let refused = |code: Code| match code {
        Code::NotAllowed | Code::ClassNotAllowed => S::NotAllowed,
        Code::TargetUnavailable | Code::NotPaired | Code::NotAccountDevice => S::Unreachable,
        Code::Busy => S::Busy,
        Code::Expired => S::Expired,
        Code::Declined => S::Cancelled,
        Code::Failed => S::Failed,
    };
    match state {
        TargetState::Waiting | TargetState::Opened | TargetState::Matched if ended => S::Cancelled,
        TargetState::Waiting => S::Waiting,
        TargetState::Opened | TargetState::Matched => S::Pairing,
        TargetState::Skipped(code) | TargetState::NotGranted(code) => refused(code),
        TargetState::Granted => S::Paired,
        TargetState::Expired => S::Expired,
        TargetState::Mismatch => S::Intercepted,
        TargetState::KeyDisagrees => S::LeftOut { offered: None },
        TargetState::AlreadyPaired => S::AlreadyPaired,
        TargetState::ResultUnknown => S::NoAnswer {
            check: Some(Action::Recheck),
        },
        TargetState::Declined => S::NotChosen,
    }
}

/// The step a reported batch stands at, for a device that accepts the list
/// itself. Callosum skips every computer as declined when its own prompt
/// wasn't confirmed, and a device that turned the list down leaves every
/// computer declined.
pub fn step_of(snapshot: &Snapshot) -> Step {
    let all = |state: TargetState| {
        !snapshot.targets.is_empty() && snapshot.targets.iter().all(|t| t.state == state)
    };
    match snapshot.state {
        State::Confirming => Step::Confirming,
        State::Offered => Step::Accepting,
        State::Pairing => Step::Pairing,
        State::Ended(Outcome::Declined) if all(TargetState::Skipped(Code::Declined)) => {
            Step::Again(Again::NotConfirmed)
        }
        State::Ended(Outcome::Declined) if all(TargetState::Declined) => {
            Step::Again(Again::NotAccepted)
        }
        State::Ended(Outcome::Cancelled)
            if snapshot.targets.iter().all(|t| {
                matches!(
                    standing(t.state, true),
                    Standing::Cancelled | Standing::NotChosen
                )
            }) =>
        {
            Step::Again(Again::Cancelled)
        }
        State::Ended(_) => Step::Ended,
    }
}

/// The step and computers for a batch this app opened for a phone or app.
/// `name` gives this app's name for a computer, by its key fingerprint or
/// the start of it, falling back to the name Callosum sent. None before
/// any open.
pub fn device_view(
    batch: &Batch,
    name: impl Fn(&str, &str) -> String,
) -> Option<(Step, Vec<Computer>)> {
    let (_, status) = batch.open()?;
    let opened = match status {
        WriteStatus::Sending => return Some((Step::Confirming, Vec::new())),
        WriteStatus::Answered(Err(failure)) => {
            return Some((Step::Again(Again::Refused(failure.clone())), Vec::new()));
        }
        WriteStatus::Answered(Ok(Reply::Cancelled)) => return None,
        WriteStatus::Answered(Ok(Reply::Opened(opened))) => opened,
    };
    let Some(snapshot) = &batch.snapshot else {
        let computers = opened
            .targets()
            .iter()
            .map(|target| Computer {
                name: Some(name(&target.short_fp, &target.name)),
                short_fp: target.short_fp.clone(),
                standing: Standing::Waiting,
            })
            .collect();
        return Some((Step::Confirming, computers));
    };
    let step = step_of(snapshot);
    let ended = matches!(snapshot.state, State::Ended(_));
    let computers = snapshot
        .targets
        .iter()
        .map(|target: &Target| Computer {
            name: Some(name(&target.fingerprint, &target.name)),
            short_fp: target.fingerprint.chars().take(8).collect(),
            standing: standing(target.state, ended),
        })
        .collect();
    Some((step, computers))
}

/// Whether the card has run its course: a last state, or nothing to show.
pub fn settled(step: &Step, computers: &[Computer]) -> bool {
    match step {
        Step::Rest { .. } | Step::Again(_) => true,
        Step::Ended => computers.iter().all(|c| c.standing.ended()),
        _ => false,
    }
}
