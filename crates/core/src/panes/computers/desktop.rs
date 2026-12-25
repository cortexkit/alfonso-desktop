use std::{borrow::Cow, time::Duration};

use crate::gate::{Operation, Press};

use super::remote::{Line, Tone};
use crate::panes::device_approvals::{OwnRequest, OwnStanding};
use crate::wire::computers::{Candidate, Computers};

pub const APP_NAME: &str = "This app";
pub const LEAVE_ID: &str = "desktop-leave";
pub const LEAVE_QUESTION: &str = "leave your account";
pub use super::actions::HOLD;

/// The sign-in choices in account-card order, with their number keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    GitHub,
    Google,
    Email,
    Apple,
    Passkey,
}

impl Way {
    pub const ALL: [Self; 5] = [
        Self::GitHub,
        Self::Google,
        Self::Email,
        Self::Apple,
        Self::Passkey,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::GitHub => "GitHub",
            Self::Google => "Google",
            Self::Email => "Email",
            Self::Apple => "Apple",
            Self::Passkey => "Passkey",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Self::GitHub => "1",
            Self::Google => "2",
            Self::Email => "3",
            Self::Apple => "4",
            Self::Passkey => "5",
        }
    }
}

/// Facts about the account and the sign-in that the front end can show.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Joining {
    NotJoined {
        ended: Option<&'static str>,
    },
    /// The computer's key store is being asked whether it keeps something,
    /// and hasn't answered for [`KEY_STORE_ASKS_AFTER`]: the system may be
    /// asking the person to unlock it.
    AskingKeyStore,
    /// The key store can't keep the sign-in, so nothing was sent for one.
    NoKeyStore(KeyStore),
    Choosing,
    EmailAddress,
    Asking,
    Browser {
        way: Way,
        code: String,
        opened: bool,
        notice: Option<BrowserNotice>,
    },
    TypeCode {
        way: Way,
        page: bool,
    },
    /// The sign-in is finished, and this computer is added with it before
    /// the app asks to join.
    AddingComputer,
    Sending,
    /// The same step once it has lasted [`STOPPABLE_AFTER`]: it can be
    /// cancelled then.
    StillSending,
    Failed(String),
    Approving {
        code: Option<String>,
        /// The request as Device approvals can know it for certain, when the
        /// account library holds all of it.
        own: Option<OwnRequest>,
    },
    Installing,
    Joined {
        computers: Option<Result<Vec<String>, String>>,
    },
    CleanupRequired,
    Unavailable {
        /// A pressed Try again waits for the key store, as in
        /// [`Self::AskingKeyStore`].
        asking: bool,
    },
}

/// Why the computer's key store can't keep the sign-in, as far as the way out
/// of it differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyStore {
    /// Linux, and nothing answers for a key store.
    LinuxMissing,
    /// Linux, and the service that answers has no default key store.
    LinuxNoDefault,
    /// Linux, and the key store is locked or refused.
    LinuxLocked,
    MacOs,
    Windows,
}

impl KeyStore {
    pub const ALL: [Self; 5] = [
        Self::LinuxMissing,
        Self::LinuxNoDefault,
        Self::LinuxLocked,
        Self::MacOs,
        Self::Windows,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Self::LinuxMissing => {
                "It keeps it in the system's key store, and none is running. Install one, such \
                 as GNOME Keyring or KWallet, sign in to your computer again, then try again."
            }
            Self::LinuxNoDefault => {
                "It keeps it in the system's key store, and this computer has none yet. Create \
                 one in Passwords and Keys or KWalletManager and make it the default, then try \
                 again."
            }
            Self::LinuxLocked => {
                "It keeps it in the system's key store, which is locked. Unlock it, then try again."
            }
            Self::MacOs => {
                "It keeps it in your login keychain, which can't be used right now. Unlock it in \
                 Keychain Access, then try again."
            }
            Self::Windows => {
                "It keeps it in Windows Credential Manager, which can't be used right now. Sign \
                 out of Windows and in again, then try again."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserNotice {
    CopyFailed,
    CopyFailedAndOpened,
    OpenFailed { copied: bool },
}

impl BrowserNotice {
    fn words(self, provider: &str) -> Cow<'static, str> {
        match self {
            Self::CopyFailed => "The code couldn’t be copied.".into(),
            Self::CopyFailedAndOpened => {
                format!("The code couldn’t be copied. Type it on {provider}’s page.").into()
            }
            Self::OpenFailed { copied: true } => {
                "The browser didn’t open. The code is copied; press again to try.".into()
            }
            Self::OpenFailed { copied: false } => {
                "The browser didn’t open and the code couldn’t be copied. Press again to try."
                    .into()
            }
        }
    }
}

/// The field a sign-in step asks the person to fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asks {
    Address,
    Code,
}

impl Asks {
    pub fn label(self) -> &'static str {
        match self {
            Self::Address => "Your email address",
            Self::Code => "The code",
        }
    }

    pub fn submit(self, text: &str) -> Option<Operation> {
        (!text.trim().is_empty()).then(|| Action::Submit(self).operation("").unwrap())
    }
}

impl Joining {
    pub fn asks(&self) -> Option<Asks> {
        match self {
            Self::EmailAddress => Some(Asks::Address),
            Self::TypeCode { .. } => Some(Asks::Code),
            _ => None,
        }
    }
}

/// An action on either the account card or a computer's pairing panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Choose,
    /// Ask the key store again, and go on with the sign-in when it works.
    TryKeyStore,
    /// Read the saved account again.
    Reopen,
    Way(Way),
    Stop,
    Submit(Asks),
    Copy,
    CopyAndOpen,
    Open,
    CancelJoin,
    Leave,
    Pair,
    Answer(bool),
    CancelPair,
    Done,
    Check,
}

impl Action {
    /// Gate authorization for the operation this press names. Checking reads
    /// the receipt of the existing attempt; it does not start a new one.
    /// Reopening only reads what is saved here. Trying the key store again
    /// goes on with an earlier press, whose operation the pane asks for.
    pub fn operation(self, target: &str) -> Option<Operation> {
        let (kind, target) = match self {
            Self::Way(way) => ("account.sign_in", way.name()),
            Self::Submit(Asks::Address) => ("account.email_code", ""),
            Self::Submit(Asks::Code) => ("account.verify", ""),
            Self::Copy => ("account.copy_code", target),
            Self::CopyAndOpen => ("account.copy_code_and_open", target),
            Self::Open => ("account.open_sign_in_page", target),
            Self::CancelJoin => ("account.cancel_join", ""),
            Self::Leave => ("account.leave", ""),
            Self::Pair => ("account.pair", target),
            Self::Answer(true) => ("account.pair_answer", "confirm"),
            Self::Answer(false) => ("account.pair_answer", "decline"),
            _ => return None,
        };
        Some(Operation {
            kind,
            target: target.into(),
            choice: if self == Self::Leave { "leave" } else { kind }.into(),
        })
    }

    pub fn key(self) -> Option<&'static str> {
        Some(match self {
            Self::Choose => "i",
            Self::Way(way) => way.key(),
            Self::Stop => "Esc",
            Self::Submit(_) | Self::Done | Self::TryKeyStore | Self::Reopen => "Enter",
            Self::Copy | Self::CopyAndOpen | Self::Open => return None,
            Self::CancelJoin => "x",
            Self::Leave => "d",
            Self::Pair => "o",
            Self::Answer(true) => "m",
            Self::Answer(false) => "n",
            Self::CancelPair => "c",
            Self::Check => "r",
        })
    }
}

/// Pairing takes precedence over the account card's keys until put away.
#[derive(Clone, Copy)]
pub enum PairKeys {
    Prompt,
    Working,
    Ended,
}

pub fn key(key: &str, state: &Joining, can_choose: bool, pair: Option<PairKeys>) -> Option<Action> {
    if let Some(pair) = pair {
        return match (key, pair) {
            ("m", PairKeys::Prompt) => Some(Action::Answer(true)),
            ("n", PairKeys::Prompt) => Some(Action::Answer(false)),
            ("c", PairKeys::Working | PairKeys::Prompt) => Some(Action::CancelPair),
            ("r", PairKeys::Ended) => Some(Action::Check),
            ("enter", PairKeys::Ended) => Some(Action::Done),
            _ => None,
        };
    }
    Some(match (key, state) {
        ("o", Joining::Joined { .. }) => Action::Pair,
        ("i", Joining::NotJoined { .. } | Joining::Failed(_)) if can_choose => Action::Choose,
        (_, Joining::Choosing) if key != "escape" => {
            Action::Way(*Way::ALL.iter().find(|way| way.key() == key)?)
        }
        (
            "escape",
            Joining::AskingKeyStore
            | Joining::Choosing
            | Joining::EmailAddress
            | Joining::Asking
            | Joining::Browser { .. }
            | Joining::TypeCode { .. }
            | Joining::AddingComputer
            | Joining::StillSending
            | Joining::Failed(_),
        ) => Action::Stop,
        ("x", Joining::Approving { .. }) => Action::CancelJoin,
        ("enter", Joining::NoKeyStore(_)) => Action::TryKeyStore,
        ("enter", Joining::Unavailable { .. }) => Action::Reopen,
        ("d", Joining::Joined { .. } | Joining::CleanupRequired | Joining::Unavailable { .. }) => {
            Action::Leave
        }
        _ => return None,
    })
}

/// Saying that the codes match takes two direct presses, unless this
/// computer confirms the pairing (`here`): its own prompt then asks before
/// anything is paired. Assistive confirmation takes one press.
pub fn arm_match(matches: bool, armed: bool, here: bool, press: Press) -> bool {
    matches && !armed && !here && press == Press::Direct
}

#[derive(Clone, Copy)]
pub enum Look {
    Plain,
    Primary,
    Armed,
    Hold,
}

#[derive(Clone, Copy)]
pub enum Mark {
    Way(Way),
    Copy,
    Copied,
}

pub struct Button {
    pub id: &'static str,
    pub label: Cow<'static, str>,
    pub look: Look,
    pub action: Action,
    pub mark: Option<Mark>,
}

const fn button(id: &'static str, label: &'static str, look: Look, action: Action) -> Button {
    Button {
        id,
        label: Cow::Borrowed(label),
        look,
        action,
        mark: None,
    }
}

const STOP: Button = button("desktop-signin-cancel", "Cancel", Look::Plain, Action::Stop);
const OPEN_ID: &str = "desktop-open-again";
const OPEN: Button = button(OPEN_ID, "Open the page again", Look::Plain, Action::Open);
const JOIN: &str = "Joining your account";
pub const COPY_FEEDBACK: Duration = Duration::from_secs(2);

fn browser_steps(
    way: Way,
    code: &str,
    opened: bool,
    notice: Option<BrowserNotice>,
    has_page: bool,
    copied: bool,
) -> Vec<Part> {
    let provider = way.name();
    let mut parts = vec![
        line(
            if opened {
                format!("Enter the code on {provider}’s page.")
            } else {
                format!("Copy this code, then enter it on {provider}’s page.")
            },
            Tone::Main,
        ),
        Part::Code(code.into()),
    ];
    parts.extend(notice.map(|notice| line(notice.words(provider), Tone::Danger)));
    if opened {
        parts.push(line(
            "Waiting for you to finish in the browser…",
            Tone::Quiet,
        ));
    }
    let primary = has_page.then(|| Button {
        id: if opened { OPEN_ID } else { "desktop-copy-open" },
        label: if opened {
            format!("Open {provider}’s page again").into()
        } else {
            format!("Copy code and open {provider}").into()
        },
        look: Look::Primary,
        action: if opened {
            Action::Open
        } else {
            Action::CopyAndOpen
        },
        mark: None,
    });
    let copy = Button {
        mark: Some(if copied { Mark::Copied } else { Mark::Copy }),
        ..button(
            "desktop-copy-code",
            if copied { "Copied" } else { "Copy code" },
            Look::Plain,
            Action::Copy,
        )
    };
    parts.push(Part::Buttons(
        primary.into_iter().chain([copy, STOP]).collect(),
    ));
    parts
}

pub enum Part {
    Line(Line),
    Code(String),
    Field(Asks),
    Buttons(Vec<Button>),
}

/// The reason to join or pair, with the action only when there is one target.
pub struct Gain<'a> {
    pub title: String,
    pub words: Option<String>,
    /// A line below the words, drawn fainter than they are.
    pub note: Option<&'static str>,
    pub action: Option<GainAction<'a>>,
}

/// How long sending the request to join takes before the card offers to cancel
/// it. An ordinary join is answered sooner, so nothing flashes up on it.
pub const STOPPABLE_AFTER: Duration = Duration::from_secs(3);

/// How long the key store gets to answer before the card says what it may be
/// waiting for. One that is unlocked answers sooner, and nothing flashes up.
pub const KEY_STORE_ASKS_AFTER: Duration = Duration::from_secs(1);
const KEY_STORE_ASKS: &str = "This computer's key store may ask you to unlock it.";

/// How long a pressed Try again waits for the saved account to be read before
/// it can be pressed again.
pub const REOPEN_LIMIT: Duration = Duration::from_secs(60);

/// What is said while the account service no longer takes calls from an app
/// this old.
pub const APP_TOO_OLD: &str = "This Alfonso is too old for your CortexKit account. Update Alfonso.";
/// What is said while the account service itself is the older side.
pub const SERVICE_TOO_OLD: &str =
    "The account service is being updated. Alfonso tries again by itself.";

/// What the offer to join says after a join was cancelled and it isn't known
/// whether the account has its request.
pub const REQUEST_MAY_BE_LISTED: &str =
    "Your request may still be in your account's list of devices. You can remove it there.";

/// What the offer to join says after a leave that couldn't tell whether the
/// account service took this app off the account's list of devices.
pub const MAY_BE_LISTED: &str =
    "This app may still be in your account's list of devices. You can remove it there.";

impl Gain<'_> {
    /// The same offer, with [`MAY_BE_LISTED`] below the words of an offer to
    /// join when `may_be_listed`.
    pub fn after_leaving(self, may_be_listed: bool) -> Self {
        let joins = matches!(self.action, Some(GainAction::Join | GainAction::SignIn));
        Self {
            note: (may_be_listed && joins).then_some(MAY_BE_LISTED),
            ..self
        }
    }
}

#[derive(Clone, Copy)]
pub enum GainAction<'a> {
    /// The same ways in as [`Self::Join`], for a person who may have no
    /// account yet: signing in makes one.
    SignIn,
    Join,
    /// Pair this app with a computer that is paired with this one.
    Pair(&'a Candidate),
    /// Pair this computer with a computer that isn't, which the app needs
    /// first.
    PairComputers(&'a Candidate),
}

impl GainAction<'_> {
    pub fn label(self, held: &Computers) -> String {
        match self {
            Self::SignIn => "Sign in or create an account".into(),
            Self::Join => "Join your account".into(),
            Self::Pair(computer) | Self::PairComputers(computer) => {
                format!("Pair with {}", super::names::shown(held, &computer.name))
            }
        }
    }
}

/// What an account is for, to a person whose computers it doesn't list yet.
pub const FIRST_ACCOUNT: &str = "With a CortexKit account you can add your phone and other \
                                 computers, and keep a backup of your chats.";

pub const MEMBER: &str =
    "This app is in your account, so it can show the Fonsos on your other computers.";
pub const LEAVE: Button = button(
    LEAVE_ID,
    "Hold to leave your account",
    Look::Hold,
    Action::Leave,
);

/// `pairable` are the computers this app can be paired with. `unpaired` are
/// those that this computer has to be paired with first; they count only
/// while the app shows no other computer's Fonsos.
/// `here_in_account` says that this computer is in an account itself, so the
/// person has one to join.
pub fn gain<'a>(
    state: &Joining,
    local: &str,
    here_in_account: bool,
    other_names: &[&str],
    pairable: &[&'a Candidate],
    unpaired: &[&'a Candidate],
    held: &Computers,
) -> Option<Gain<'a>> {
    let (words, action) = match state {
        Joining::NotJoined { .. } => match other_names {
            // Nobody's other computers are known before this one is in an
            // account, so this is where a new person starts.
            [] if !here_in_account => (Some(FIRST_ACCOUNT.into()), Some(GainAction::SignIn)),
            [name] => (
                Some(format!("Join your account to see the ones on {name} too.")),
                Some(GainAction::Join),
            ),
            _ => (
                Some("Join your account to see the ones on your other computers too.".into()),
                Some(GainAction::Join),
            ),
        },
        Joining::Joined { .. } if pairable.is_empty() => match unpaired {
            [] => return None,
            [computer] => (
                Some(format!(
                    "Pair with {} to see the ones there too.",
                    super::names::shown(held, &computer.name)
                )),
                Some(GainAction::PairComputers(computer)),
            ),
            _ => (
                Some("Pair with a computer, in its row, to see its Fonsos too.".into()),
                None,
            ),
        },
        Joining::Joined { .. } => match pairable {
            [computer] => (
                Some(format!(
                    "Pair this app with {} to see the ones there too.",
                    super::names::shown(held, &computer.name)
                )),
                Some(GainAction::Pair(computer)),
            ),
            _ => (
                Some("Pair this app with a computer, in its row, to see its Fonsos too.".into()),
                None,
            ),
        },
        _ => return None,
    };
    Some(Gain {
        title: format!("This app shows only the Fonsos on {local}."),
        words,
        note: None,
        action,
    })
}

pub fn not_paired(name: &str) -> String {
    format!("This app isn't paired with {name}, so its Fonsos don't show here.")
}

pub fn pairing_row(name: &str) -> String {
    format!("Pairing this app with {name}…")
}

pub const PAIR: Button = button("desktop-pair", "Pair this app", Look::Primary, Action::Pair);

/// The plain facts a pairing driver supplies about the current attempt.
pub enum PairState<'a> {
    Connecting,
    Compare {
        code: &'a str,
        here: Option<Option<&'a str>>,
        armed: bool,
    },
    AwaitingGrant,
    Checking,
    Granted,
    Mismatch,
    Declined,
    Cancelled,
    NotGranted(Unpaired),
    Unknown,
    Superseded {
        pinned: bool,
    },
    StillUnknown,
    Refused {
        words: &'a str,
        check: bool,
    },
}

/// What is said over a pairing that isn't finished yet when the account had
/// removed the computer `name` before it joined again.
pub fn joined_again(name: &str, pair: &PairState<'_>) -> Option<Line> {
    matches!(pair, PairState::Connecting | PairState::Compare { .. }).then(|| {
        let words = format!(
            "{name} was removed from your account before, and has joined it again. Pair it only \
             if you know about that."
        );
        Line {
            words,
            tone: Tone::Main,
        }
    })
}

/// Why an attempt to pair this app ended without pairing it, as far as its
/// words need to tell. Only `Refused` says the computer turned the app away;
/// the others say what went wrong instead, so a computer that was never
/// asked, or never answered, doesn't read as one that said no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unpaired {
    /// The computer, or the computer confirming for it, turned this app away.
    Refused,
    /// The time to finish ran out before the computer answered.
    Expired,
    /// The computer couldn't be reached, or the connection to it broke.
    Unreachable,
    /// The computer that answered wasn't the one the account lists.
    WrongComputer,
    /// Something failed on this computer or in the exchange itself.
    Failed,
}

impl Unpaired {
    pub const ALL: [Self; 5] = [
        Self::Refused,
        Self::Expired,
        Self::Unreachable,
        Self::WrongComputer,
        Self::Failed,
    ];

    /// The line that ends an attempt with `name`.
    pub fn words(self, name: &str) -> String {
        match self {
            Self::Refused => format!("{name} {} Nothing was paired.", crate::wire::APP_NOT_LET_IN),
            Self::Expired => "The pairing wasn’t confirmed in time. Nothing was paired.".into(),
            Self::Unreachable => format!("{name} couldn’t be reached. Nothing was paired."),
            Self::WrongComputer => format!(
                "{name}, or the way to it, isn’t what your account says, so pairing stopped. Nothing was paired."
            ),
            Self::Failed => {
                format!("Something went wrong while pairing with {name}. Nothing was paired.")
            }
        }
    }
}

/// Why pressing Pair started nothing. The computer this app runs on (`here`)
/// has to confirm the app for `target`, which it does only when the app asks
/// it to; without that the attempt could only wait until it ran out.
pub fn cant_ask(here: &str, target: &str) -> String {
    format!("{here} has to confirm this app for {target}, and this app can’t ask it right now.")
}

pub enum PairPart {
    Line(Line),
    Codes(Vec<(&'static str, Option<String>)>),
    Buttons(Vec<Button>),
}

pub const WAIT_CODE: &str = "Waiting for its code…";

/// Give replies that do not already name the computer some context outside its row.
pub fn pairing_title(name: &str, state: &PairState<'_>) -> Option<String> {
    matches!(
        state,
        PairState::Declined | PairState::Cancelled | PairState::Refused { .. }
    )
    .then(|| format!("Pairing this app with {name}"))
}

/// The in-progress panel, or the answer kept until the person puts it away.
pub fn pairing(name: &str, state: PairState<'_>) -> Vec<PairPart> {
    use Look::{Armed, Plain, Primary};
    use PairPart::{Buttons, Codes};
    use Tone::{Danger, Main, Quiet, Soft};
    let line = |words, tone| PairPart::Line(Line { words, tone });
    let done = button("desktop-pairing-Enter", "Done", Plain, Action::Done);
    let check_again = button("desktop-pairing-r", "Check again", Plain, Action::Check);
    let cancel = button("desktop-pairing-c", "Cancel", Plain, Action::CancelPair);
    let ended = |words, tone, check: bool| {
        vec![
            line(words, tone),
            Buttons(
                check
                    .then_some(check_again)
                    .into_iter()
                    .chain([done])
                    .collect(),
            ),
        ]
    };
    match state {
        PairState::Connecting => vec![
            line(format!("Connecting this app to {name}…"), Quiet),
            Buttons(vec![cancel]),
        ],
        PairState::Compare { code, here, armed } => {
            let words = if here.is_some() {
                format!(
                    "Pairing this app with {name}. This computer is paired with \
                         {name}, so it confirms. Check that both codes are the same."
                )
            } else {
                format!(
                    "Pairing this app with {name}. On a computer paired with {name}, \
                         open {name}’s row in Computers, choose Add a phone or app to {name}, \
                         pick this app, and check that its code is this one."
                )
            };
            let mut parts = vec![
                line(words, Main),
                Codes(
                    std::iter::once((APP_NAME, Some(grouped(code))))
                        .chain(here.map(|code| ("This computer", code.map(grouped))))
                        .collect(),
                ),
                Buttons(vec![
                    button(
                        "desktop-pairing-m",
                        if armed {
                            "Press again to confirm"
                        } else {
                            "They match"
                        },
                        if armed { Armed } else { Primary },
                        Action::Answer(true),
                    ),
                    button(
                        "desktop-pairing-n",
                        "They don’t match",
                        Plain,
                        Action::Answer(false),
                    ),
                    cancel,
                ]),
            ];
            if here.is_some() {
                parts.push(line(
                    "After you confirm, this computer asks once more in its own system prompt."
                        .into(),
                    Quiet,
                ));
            }
            parts
        }
        PairState::AwaitingGrant => vec![line(
            format!("Confirmed. Waiting for {name} to let this app in…"),
            Quiet,
        )],
        PairState::Checking => vec![line(format!("Checking with {name}…"), Quiet)],
        PairState::Granted => ended(format!("Paired with {name}."), Soft, false),
        PairState::Mismatch => ended(
            format!(
                "The codes differ, so pairing stopped. {name}, or the way to it, isn’t what your account says. Nothing was paired."
            ),
            Danger,
            false,
        ),
        PairState::Declined => ended(
            "The pairing was turned down. Nothing was paired.".into(),
            Soft,
            false,
        ),
        PairState::Cancelled => ended("Pairing was cancelled.".into(), Soft, false),
        PairState::NotGranted(why) => ended(why.words(name), Soft, false),
        PairState::Unknown => ended(
            format!(
                "No answer came back, so it isn’t known whether {name} let this app in. Check again asks {name}."
            ),
            Soft,
            true,
        ),
        PairState::Superseded { pinned: true } => ended(
            format!("This app is paired with {name} from another attempt."),
            Soft,
            false,
        ),
        PairState::Superseded { pinned: false } => ended(
            format!("{name} no longer knows that attempt. Pair again to be sure."),
            Soft,
            false,
        ),
        PairState::StillUnknown => ended(
            format!("{name} still can’t say. Check again later."),
            Soft,
            true,
        ),
        PairState::Refused { words, check } => ended(words.into(), Danger, check),
    }
}

fn line(words: impl Into<String>, tone: Tone) -> Part {
    Part::Line(Line {
        words: words.into(),
        tone,
    })
}

pub fn code_label(code: &str) -> String {
    format!("Code {code}")
}

/// Groups an approval or pairing code for reading aloud. A code that comes
/// with its own separators, such as "6130-8098-6999", keeps its groups,
/// shown with spaces; one without any is grouped in threes.
pub fn grouped(code: &str) -> String {
    let separator = |c: char| c.is_whitespace() || c == '-';
    if code.trim_matches(separator).contains(separator) {
        return code
            .split(separator)
            .filter(|group| !group.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
    }
    let digits: String = code.chars().filter(|c| !separator(*c)).collect();
    digits
        .as_bytes()
        .chunks(3)
        .map(String::from_utf8_lossy)
        .collect::<Vec<_>>()
        .join(" ")
}

/// Account steps in reading order. A browser control only appears when the
/// driver actually holds a URL, not merely when a sample depicts a browser.
/// `own` is where the app's own request stands in this computer's Device
/// approvals.
pub fn steps(
    state: &Joining,
    own: OwnStanding,
    busy: bool,
    refusal: Option<&str>,
    has_page: bool,
    copied: bool,
) -> (Option<&'static str>, Vec<Part>) {
    use Look::{Hold, Plain, Primary};
    use Part::{Buttons, Code, Field};
    use Tone::{Danger, Main, Quiet, Soft};
    let leave = |label| Buttons(vec![button(LEAVE_ID, label, Hold, Action::Leave)]);
    let installing = || {
        (
            "Approved",
            vec![line("Finishing joining your account…", Quiet)],
        )
    };
    let (title, mut parts) = match state {
        Joining::NotJoined { ended } => {
            ("", ended.iter().map(|words| line(*words, Quiet)).collect())
        }
        Joining::AskingKeyStore => (JOIN, vec![line(KEY_STORE_ASKS, Quiet), Buttons(vec![STOP])]),
        Joining::NoKeyStore(store) => (
            "Alfonso can't keep your sign-in on this computer yet",
            vec![
                line(store.words(), Soft),
                Buttons(vec![button(
                    "desktop-key-store-again",
                    "Try again",
                    Primary,
                    Action::TryKeyStore,
                )]),
            ],
        ),
        Joining::Choosing => (
            JOIN,
            vec![
                line(
                    "Sign in to your account. The sign-in stays in this app’s memory \
                  and is dropped once this app has asked to join.",
                    Soft,
                ),
                Buttons(
                    Way::ALL
                        .into_iter()
                        .map(|way| Button {
                            mark: Some(Mark::Way(way)),
                            ..button("desktop-way", way.name(), Plain, Action::Way(way))
                        })
                        .chain([STOP])
                        .collect(),
                ),
            ],
        ),
        Joining::EmailAddress => (
            JOIN,
            vec![
                line(
                    "Type your account’s email address. A code goes to it.",
                    Soft,
                ),
                Field(Asks::Address),
                Buttons(vec![
                    button(
                        "desktop-email-send",
                        "Send code",
                        Primary,
                        Action::Submit(Asks::Address),
                    ),
                    STOP,
                ]),
            ],
        ),
        Joining::Asking => (
            JOIN,
            vec![
                line("Asking the account service…", Quiet),
                Buttons(vec![STOP]),
            ],
        ),
        Joining::Browser {
            way,
            code,
            opened,
            notice,
        } => (
            JOIN,
            browser_steps(*way, code, *opened, *notice, has_page, copied),
        ),
        Joining::TypeCode { way, page } => (
            JOIN,
            vec![
                line(
                    if *way == Way::Email {
                        "Type the code your email sent.".into()
                    } else {
                        format!(
                            "Finish with {} in your browser, then type the code the page shows.",
                            way.name()
                        )
                    },
                    Soft,
                ),
                Field(Asks::Code),
                Buttons(
                    [button(
                        "desktop-code-send",
                        "Sign in",
                        Primary,
                        Action::Submit(Asks::Code),
                    )]
                    .into_iter()
                    .chain((*page && has_page).then_some(OPEN))
                    .chain([STOP])
                    .collect(),
                ),
            ],
        ),
        Joining::AddingComputer => (
            JOIN,
            vec![line("Adding this computer…", Quiet), Buttons(vec![STOP])],
        ),
        Joining::Sending | Joining::StillSending => (
            JOIN,
            [line("Sending this app’s request to your account…", Quiet)]
                .into_iter()
                .chain((*state == Joining::StillSending).then(|| Buttons(vec![STOP])))
                .collect(),
        ),
        Joining::Failed(words) => (
            JOIN,
            vec![
                line(words, Danger),
                Buttons(vec![
                    button("desktop-join-again", "Try again", Primary, Action::Choose),
                    STOP,
                ]),
            ],
        ),
        // This computer's approval was taken, and the account library learns
        // of it at its next status read: the card says what it will say then.
        Joining::Approving { .. } if own == OwnStanding::Approved => installing(),
        Joining::Approving { code, .. } => (
            "Waiting for approval",
            [line(
                "Approve this app on your phone, or on a computer in your account, \
            by typing this code there.",
                Main,
            )]
            .into_iter()
            .chain(code.as_deref().map(|code| Code(grouped(code))))
            .chain((own == OwnStanding::Listed).then(|| {
                line(
                    "This computer is in your account, so you can approve it below.",
                    Soft,
                )
            }))
            .chain([Buttons(vec![button(
                "desktop-approval-cancel",
                if busy {
                    "Cancelling…"
                } else {
                    "Cancel the request"
                },
                Plain,
                Action::CancelJoin,
            )])])
            .collect(),
        ),
        Joining::Installing => installing(),
        Joining::Joined { computers } => (
            "",
            match computers {
                None => vec![line("Reading your account’s computers…", Soft)],
                Some(Err(words)) => vec![line(words, Soft)],
                Some(Ok(_)) => Vec::new(),
            },
        ),
        Joining::CleanupRequired => (
            "Leaving didn’t finish",
            vec![
                line(
                    "Some of this app’s account details are still on this \
            computer. Leave again to remove them.",
                    Soft,
                ),
                leave("Hold to leave again"),
            ],
        ),
        Joining::Unavailable { asking } => (
            "Account details can’t be read",
            [
                line(
                    "Alfonso can't read its saved account details from the system's key store. \
                     If the key store is locked, unlock it and try again. Leaving removes the \
                     details, and then this app can join again.",
                    Soft,
                ),
                Buttons(vec![
                    button("desktop-reopen", "Try again", Primary, Action::Reopen),
                    LEAVE,
                ]),
            ]
            .into_iter()
            // Below the buttons, so that none of them moves.
            .chain(asking.then(|| line(KEY_STORE_ASKS, Quiet)))
            .collect(),
        ),
    };
    parts.extend(refusal.map(|words| line(words, Danger)));
    ((!title.is_empty()).then_some(title), parts)
}

#[cfg(test)]
mod key_store_tests;
#[cfg(test)]
mod sign_in_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn label(action: GainAction<'_>) -> String {
        action.label(&Computers::default())
    }

    fn gain<'a>(
        state: &Joining,
        local: &str,
        in_account: bool,
        other_names: &[&str],
        pairable: &[&'a Candidate],
        unpaired: &[&'a Candidate],
    ) -> Option<Gain<'a>> {
        super::gain(
            state,
            local,
            in_account,
            other_names,
            pairable,
            unpaired,
            &Computers::default(),
        )
    }

    #[test]
    fn computers_account_gain_before_joining() {
        let state = Joining::NotJoined { ended: None };
        assert!(key("i", &state, false, None).is_none());

        for (others, expected) in [
            (&[][..], (FIRST_ACCOUNT, "Sign in or create an account")),
            (
                &["Test VM"][..],
                (
                    "Join your account to see the ones on Test VM too.",
                    "Join your account",
                ),
            ),
            (
                &["Test VM", "Build box"][..],
                (
                    "Join your account to see the ones on your other computers too.",
                    "Join your account",
                ),
            ),
        ] {
            let open = gain(&state, "mac-garden", false, others, &[], &[]).unwrap();
            assert_eq!(open.title, "This app shows only the Fonsos on mac-garden.");
            assert_eq!(open.words.as_deref(), Some(expected.0));
            assert_eq!(open.note, None);
            assert_eq!(open.action.map(label).as_deref(), Some(expected.1));
        }
        for in_an_account in [true, false] {
            let offer = || gain(&state, "mac-garden", in_an_account, &[], &[], &[]).unwrap();
            assert_eq!(offer().after_leaving(false).note, None);
            assert_eq!(
                offer().after_leaving(true).note,
                Some(
                    "This app may still be in your account's list of devices. \
                     You can remove it there."
                )
            );
        }
        let own = gain(&state, "mac-garden", true, &[], &[], &[]).unwrap();
        assert_eq!(
            own.action.map(label).as_deref(),
            Some("Join your account"),
            "a computer in an account shows that the person has one"
        );
    }

    #[test]
    fn computers_account_gain_and_membership_after_joining() {
        let candidate = |name: &str| Candidate {
            name: name.into(),
            fingerprint: name.into(),
            platform: "macos".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        };
        let vm = candidate("Test VM");
        let other = candidate("Build box");
        let state = Joining::Joined {
            computers: Some(Ok(vec![])),
        };
        assert!(gain(&state, "mac-garden", false, &[], &[], &[]).is_none());
        let single = gain(&state, "mac-garden", false, &[], &[&vm], &[]).unwrap();
        assert_eq!(
            single.title,
            "This app shows only the Fonsos on mac-garden."
        );
        assert_eq!(
            single.words.as_deref(),
            Some("Pair this app with Test VM to see the ones there too.")
        );
        assert_eq!(
            single.action.map(label).as_deref(),
            Some("Pair with Test VM")
        );
        assert!(
            matches!(single.action, Some(GainAction::Pair(c)) if c.fingerprint == vm.fingerprint)
        );
        assert_eq!(
            single.after_leaving(true).note,
            None,
            "an app that is in the account belongs in its list"
        );
        let several = gain(&state, "mac-garden", false, &[], &[&vm, &other], &[]).unwrap();
        assert_eq!(
            several.words.as_deref(),
            Some("Pair this app with a computer, in its row, to see its Fonsos too.")
        );
        assert!(several.action.is_none());
        // A computer that isn't paired with this one yet comes first itself,
        // and only where the app has no computer to be paired with.
        let first = gain(&state, "mac-garden", false, &[], &[], &[&vm]).unwrap();
        assert_eq!(
            first.words.as_deref(),
            Some("Pair with Test VM to see the ones there too.")
        );
        assert_eq!(
            first.action.map(label).as_deref(),
            Some("Pair with Test VM")
        );
        assert!(matches!(first.action, Some(GainAction::PairComputers(_))));
        let choice = gain(&state, "mac-garden", false, &[], &[], &[&vm, &other]).unwrap();
        assert_eq!(
            choice.words.as_deref(),
            Some("Pair with a computer, in its row, to see its Fonsos too.")
        );
        assert!(choice.action.is_none());
        let both = gain(&state, "mac-garden", false, &[], &[&vm], &[&other]).unwrap();
        assert!(matches!(both.action, Some(GainAction::Pair(c)) if c.name == "Test VM"));
        assert_eq!(
            MEMBER,
            "This app is in your account, so it can show the Fonsos on your other computers."
        );
        assert_eq!(LEAVE.label, "Hold to leave your account");
    }

    #[test]
    fn computers_sign_in_keys_name_the_provider_to_the_gate() {
        let action = key("5", &Joining::Choosing, true, None).unwrap();
        assert_eq!(action, Action::Way(Way::Passkey));
        assert_eq!(
            action.operation("").unwrap(),
            Operation {
                kind: "account.sign_in",
                target: "Passkey".into(),
                choice: "account.sign_in".into(),
            }
        );
        assert_eq!(
            key("escape", &Joining::Choosing, true, None),
            Some(Action::Stop)
        );
        assert!(Asks::Address.submit(" \n").is_none());
    }

    /// An attempt that ended unpaired says why, and only a refusal reads as
    /// the computer turning the app away: one that ran out of time or
    /// couldn't be reached was never asked, or never answered.
    #[test]
    fn an_unpaired_attempt_reads_as_a_refusal_only_when_it_was_one() {
        let refusal = "Test VM didn’t let this app in. Nothing was paired.";
        for why in Unpaired::ALL {
            let parts = pairing("Test VM", PairState::NotGranted(why));
            let [PairPart::Line(line), PairPart::Buttons(buttons)] = &parts[..] else {
                panic!("{why:?} drew another panel");
            };
            assert_eq!(line.words, why.words("Test VM"));
            assert_eq!(line.words == refusal, why == Unpaired::Refused, "{why:?}");
            assert!(line.words.ends_with("Nothing was paired."), "{why:?}");
            assert_eq!(
                buttons.iter().map(|b| b.label.as_ref()).collect::<Vec<_>>(),
                ["Done"]
            );
        }
        assert_eq!(
            Unpaired::Expired.words("Test VM"),
            "The pairing wasn’t confirmed in time. Nothing was paired."
        );
        assert_eq!(
            Unpaired::Unreachable.words("Test VM"),
            "Test VM couldn’t be reached. Nothing was paired."
        );
        assert_eq!(
            cant_ask("mac-garden", "Test VM"),
            "mac-garden has to confirm this app for Test VM, and this app can’t ask it right now."
        );
    }
}
