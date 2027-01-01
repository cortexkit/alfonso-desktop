use std::{borrow::Cow, time::Duration};

use crate::{
    clock::Zone,
    gate::{Operation, Press},
    times,
};

use super::remote::{Line, Tone};
use crate::model::{clock, day};
use crate::panes::device_approvals::{OwnRequest, OwnStanding};
use crate::wire::computers::{Candidate, Computers};

pub const APP_NAME: &str = "This app";
pub const LEAVE_ID: &str = "desktop-leave";
pub const SECOND_ACCOUNT_ID: &str = "desktop-second-account";
pub const CHANGE_ADDRESS: &str = "desktop-change-address";
pub const SEND_AGAIN: &str = "desktop-send-again";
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
        /// The provider hasn't answered the account service for
        /// [`SILENT_AFTER`]. The app goes on asking.
        silent: bool,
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
    Cooldown {
        received: i64,
        until: i64,
        reason: WaitReason,
    },
    /// The account service refused to open a second account for the address:
    /// `ways` are the sign-ins that already reach it, in the order the service
    /// gave them, and `tried` is the way this sign-in used. The sign-in itself
    /// has ended and can never be finished.
    HasAccount {
        ways: Vec<Way>,
        tried: Way,
    },
    Approving {
        code: Option<String>,
        activate_after_ms: Option<i64>,
        /// A local terminal signed in to the same account can show its waiting devices.
        terminal_here: bool,
        /// The request as Device approvals can know it for certain, when the
        /// account library holds all of it.
        own: Option<OwnRequest>,
    },
    /// The request was approved, but this computer couldn't check that the
    /// answer came from CortexKit. It holds the sentence that says so. The
    /// request stays saved, and the app goes on trying by itself.
    Unproven(String),
    Installing,
    Joined {
        computers: Option<Result<Vec<String>, String>>,
    },
    CleanupRequired,
    /// The saved account details couldn't be opened, so it isn't known whether
    /// the app is in an account. It tries again by itself.
    NotOpened(NotOpened),
    Unavailable {
        /// A pressed Try again waits for the key store, as in
        /// [`Self::AskingKeyStore`].
        asking: bool,
    },
}

/// Whether what this app signs for all computers counts on each of them. A
/// computer takes it when it says so of `own_key`, this app's key, or when
/// this app is in the account and paired with that computer. A sleeping
/// computer is not a refusal then; a known registration that cannot verify
/// this app's key is.
pub fn signs_shared_permissions(
    joining: Option<&Joining>,
    inventory: Option<&crate::wire::computers::Inventory>,
    own_key: Option<&str>,
    paired: impl Fn(&str) -> bool,
    permission: impl Fn(&str) -> Option<crate::approval_registration::Permission>,
) -> bool {
    use crate::approval_registration::Permission;
    use crate::wire::computers::{Device, OurApp};
    let joined = matches!(joining, Some(Joining::Joined { .. }));
    let kept = |device: &Device| matches!(&device.our_app, Some(OurApp::Kept(key)) if own_key == Some(key.as_str()));
    inventory.is_some_and(|inventory| {
        let mut computers = inventory
            .devices
            .iter()
            .filter(|device| {
                device.class == "computer"
                    && device
                        .trust
                        .as_deref()
                        .is_none_or(|trust| trust == "verified")
            })
            .peekable();
        (joined || computers.peek().is_some())
            && computers.all(|device| {
                let id = &device.fingerprint;
                kept(device)
                    || joined
                        && paired(id)
                        && !matches!(
                            permission(id),
                            Some(
                                Permission::Off
                                    | Permission::Lost
                                    | Permission::Unverified
                                    | Permission::RegisteredElsewhere
                                    | Permission::KeyUnavailable
                                    | Permission::SetupUnconfirmed
                                    | Permission::TurnOffUnconfirmed
                            )
                        )
            })
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WaitReason {
    EnrollmentCooldown,
    Other(String),
}

impl WaitReason {
    pub fn words(&self, until: i64, zone: Zone) -> String {
        match self {
            Self::EnrollmentCooldown => ask_again_at("This app", until, zone),
            Self::Other(words) => words.clone(),
        }
    }
}

pub(super) fn ask_again_at(who: &str, until: i64, zone: Zone) -> String {
    format!(
        "{who} can ask again on {} at {}.",
        day(until, zone),
        clock(until, zone)
    )
}

pub(super) fn waiting_words(who: &str, at: Option<i64>, now: i64, zone: Zone) -> String {
    let cancel = "If you cancel, this device can ask again only after 24 hours.";
    let Some(at) = at else {
        return cancel.into();
    };
    let when = if at <= now {
        "soon".into()
    } else {
        format!("on {} at {}", day(at, zone), clock(at, zone))
    };
    format!("If nobody answers, {who} joins by itself {when}. {cancel}")
}

/// Why the saved account details couldn't be opened, as far as the way out of
/// it differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotOpened {
    /// Their file can't be read, or not written, as on a full disk.
    Unusable,
    /// A newer version of the app wrote it.
    Newer,
}

impl NotOpened {
    fn words(self) -> &'static str {
        match self {
            Self::Unusable => {
                "Alfonso can’t open its saved account details on this computer. Check that the \
                 disk isn’t full, then try again."
            }
            Self::Newer => {
                "A newer version of Alfonso saved your account details. Update Alfonso to use \
                 them."
            }
        }
    }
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
                "It keeps it in the system’s key store, and none is running. Install one, such \
                 as GNOME Keyring or KWallet, sign in to your computer again, then try again."
            }
            Self::LinuxNoDefault => {
                "It keeps it in the system’s key store, and this computer has none yet. Create \
                 one in Passwords and Keys or KWalletManager and make it the default, then try \
                 again."
            }
            Self::LinuxLocked => {
                "It keeps it in the system’s key store, which is locked. Unlock it, then try again."
            }
            Self::MacOs => {
                "It keeps it in your login keychain, which can’t be used right now. Unlock it in \
                 Keychain Access, then try again."
            }
            Self::Windows => {
                "It keeps it in Windows Credential Manager, which can’t be used right now. Sign \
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
    /// Fetch the answer to an approved request again.
    Collect,
    Way(Way),
    /// Start the way that was tried again, asking for a second account.
    SecondAccount,
    Stop,
    Submit(Asks),
    ChangeAddress(u64),
    SendAgain(u64),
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
    /// Reopening only reads what is saved here. Collecting makes the app's own
    /// next try at a request made before come at once, and asks for nothing
    /// new. Trying the key store again goes on with an earlier press, whose operation the pane asks for.
    pub fn operation(self, target: &str) -> Option<Operation> {
        let (kind, target) = match self {
            Self::Way(way) => ("account.sign_in", way.name()),
            Self::SecondAccount => ("account.sign_in_second", target),
            Self::Submit(Asks::Address) => ("account.email_code", ""),
            Self::SendAgain(_) => ("account.email_code", target),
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
            Self::ChangeAddress(_) | Self::SendAgain(_) => return None,
            Self::Submit(_) | Self::Done | Self::TryKeyStore | Self::Reopen | Self::Collect => {
                "Enter"
            }
            Self::Copy | Self::CopyAndOpen | Self::Open | Self::SecondAccount => return None,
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
        ("i", Joining::HasAccount { ways, .. }) if ways.is_empty() && can_choose => Action::Choose,
        (_, Joining::Choosing) if key != "escape" => {
            Action::Way(*Way::ALL.iter().find(|way| way.key() == key)?)
        }
        (_, Joining::HasAccount { ways, .. }) if key != "escape" => {
            Action::Way(ways.iter().find(|way| way.key() == key).copied()?)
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
            | Joining::HasAccount { .. }
            | Joining::Failed(_),
        ) => Action::Stop,
        ("x", Joining::Approving { .. } | Joining::Unproven(_)) => Action::CancelJoin,
        ("enter", Joining::Unproven(_)) => Action::Collect,
        ("enter", Joining::NoKeyStore(_)) => Action::TryKeyStore,
        ("enter", Joining::NotOpened(_) | Joining::Unavailable { .. }) => Action::Reopen,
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
    Disabled,
    /// Words only, quiet and link-like, below the card's buttons.
    Quiet,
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
const SIGN_IN: Button = button(
    "desktop-code-send",
    "Sign in",
    Look::Primary,
    Action::Submit(Asks::Code),
);

/// Only an email challenge for joining can be replaced here. The proof for
/// deleting an account has its own sign-in and never uses these controls.
pub fn email_code_steps(
    address: &str,
    attempt: u64,
    refusal: Option<&str>,
) -> (Option<&'static str>, Vec<Part>) {
    let mut parts = vec![
        line(format!("Enter the code for {address}."), Tone::Soft),
        Part::Field(Asks::Code),
        Part::Buttons(vec![SIGN_IN, STOP]),
        Part::Buttons(vec![
            button(
                CHANGE_ADDRESS,
                "Change address",
                Look::Quiet,
                Action::ChangeAddress(attempt),
            ),
            button(
                SEND_AGAIN,
                "Send again",
                Look::Quiet,
                Action::SendAgain(attempt),
            ),
        ]),
    ];
    parts.extend(refusal.map(|words| line(words, Tone::Danger)));
    (Some(JOIN), parts)
}

fn cancel_request(busy: bool) -> Button {
    button(
        "desktop-approval-cancel",
        if busy {
            "Cancelling…"
        } else {
            "Cancel the request"
        },
        Look::Plain,
        Action::CancelJoin,
    )
}

pub const COPY_FEEDBACK: Duration = Duration::from_secs(2);

fn browser_steps(
    way: Way,
    code: &str,
    opened: bool,
    silent: bool,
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
    if silent {
        parts.push(line(
            format!("{provider} isn’t answering right now. Still trying…"),
            Tone::Soft,
        ));
    } else if opened {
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
    let another = silent.then(|| {
        button(
            "desktop-another-way",
            "Choose another way",
            Look::Plain,
            Action::Choose,
        )
    });
    parts.push(Part::Buttons(
        primary
            .into_iter()
            .chain([copy])
            .chain(another)
            .chain([STOP])
            .collect(),
    ));
    parts
}

pub enum Part {
    Line(Line),
    Code(String),
    Command(&'static str),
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

/// How long a provider answers nothing before the card says so. A single
/// failed question is over long before that.
pub const SILENT_AFTER: Duration = Duration::from_secs(60);

/// How long sending the request to join takes before the card offers to cancel
/// it. An ordinary join is answered sooner, so nothing flashes up on it.
pub const STOPPABLE_AFTER: Duration = Duration::from_secs(3);

/// How long the key store gets to answer before the card says what it may be
/// waiting for. One that is unlocked answers sooner, and nothing flashes up.
pub const KEY_STORE_ASKS_AFTER: Duration = Duration::from_secs(1);

/// Under [`UNREADABLE`]. macOS asks the person itself, also after a no to its
/// question, which is the usual way to get here.
fn key_store_unread(macos: bool) -> &'static str {
    if macos {
        "Alfonso can’t read its saved account details from your keychain. Press Try again. When \
         macOS asks for your password, enter it and choose Always Allow. Leaving removes the \
         details, and then this app can join again."
    } else {
        "Alfonso can’t read its saved account details from the system’s key store. If the key \
         store is locked, unlock it and try again. Leaving removes the details, and then this app \
         can join again."
    }
}

const KEY_STORE_ASKS: &str = "This computer’s key store may ask you to unlock it.";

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
    "Your request may still be in your account’s list of devices. You can remove it there.";

/// What the offer to join says after a leave that couldn't tell whether the
/// account service took this app off the account's list of devices.
pub const MAY_BE_LISTED: &str =
    "This app may still be in your account’s list of devices. You can remove it there.";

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
                format!("Pair with {}", super::called(held, &computer.fingerprint))
            }
        }
    }
}

/// What an account is for, to a person whose computers it doesn't list yet.
pub const FIRST_ACCOUNT: &str = "With a CortexKit account you can add your phone and other \
                                 computers, and keep a backup of your chats.";

pub const MEMBER: &str =
    "This app is in your account, so it can show the Fonsos on your other computers.";
/// In the place of [`MEMBER`] when the computer the app runs on is in the
/// account as well, as it is after a sign-in that added both.
pub const BOTH_MEMBERS: &str = "This app and this computer are in your account. The app can show the \
                                Fonsos on your other computers.";
const UNREADABLE: &str = "Account details can’t be read";
const REOPEN: Button = button("desktop-reopen", "Try again", Look::Primary, Action::Reopen);
pub const LEAVE: Button = button(
    LEAVE_ID,
    "Hold to leave your account",
    Look::Hold,
    Action::Leave,
);
pub const REMOVE_SAVED_ACCOUNT: Button = button(LEAVE_ID, "Remove them", Look::Hold, Action::Leave);
pub const ACCOUNT_ENDED: &str = "No longer in your account";
pub const APP_REMOVED_REASON: &str = "Your account no longer lists Alfonso on this computer.";
/// In the place of [`APP_REMOVED_REASON`] when the computer itself isn't in an
/// account any more either.
pub const COMPUTER_REMOVED_REASON: &str = "Your account no longer lists this computer.";
pub const SIGN_IN_ENDED_REASON: &str = "This app’s sign-in ended.";
pub const JOIN_AGAIN: &str = "Join again…";
pub const REMOVE_BEFORE_JOIN: &str = "The old pairings no longer work, so they have to go first.";

pub(super) fn unopened_chats(name: Option<&str>) -> String {
    let where_ = name.unwrap_or("your other computers");
    format!("This app can’t open the chats on {where_} yet.")
}

/// `pairable` are the computers this app can be paired with. `unpaired` are
/// those that this computer has to be paired with first.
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
    let (title, words, action) = match state {
        Joining::NotJoined { .. } => match other_names {
            // Nobody's other computers are known before this one is in an
            // account, so this is where a new person starts.
            [] if !here_in_account => (
                format!("This app shows only the Fonsos on {local}."),
                FIRST_ACCOUNT.into(),
                Some(GainAction::SignIn),
            ),
            [name] => (
                unopened_chats(Some(name)),
                format!("Join your account to see {name}’s chats, permissions and settings too."),
                Some(GainAction::Join),
            ),
            _ => (
                unopened_chats(None),
                "Join your account to see the chats, permissions and settings of your other computers too."
                    .into(),
                Some(GainAction::Join),
            ),
        },
        Joining::Joined { .. } => {
            let pair_app = !pairable.is_empty();
            let (candidates, verb) = if pair_app {
                (pairable, "Pair this app with")
            } else {
                (unpaired, "Pair with")
            };
            match candidates {
                [] => return None,
                [computer] => {
                    let name = super::called(held, &computer.fingerprint);
                    (
                        unopened_chats(Some(name)),
                        format!("{verb} {name} to see its chats, permissions and settings too."),
                        Some(if pair_app {
                            GainAction::Pair(computer)
                        } else {
                            GainAction::PairComputers(computer)
                        }),
                    )
                }
                _ => (
                    unopened_chats(None),
                    format!(
                        "{verb} a computer, in its row, to see its chats, permissions and settings too."
                    ),
                    None,
                ),
            }
        }
        _ => return None,
    };
    Some(Gain {
        title,
        words: Some(words),
        note: None,
        action,
    })
}

/// What the row of the computer `name` says while this app is in no account.
/// None while that isn't known, and none from the first step of joining on,
/// which the account card shows.
pub fn outside_account(state: &Joining, local: &str, name: &str) -> Option<String> {
    matches!(state, Joining::NotJoined { .. }).then(|| {
        format!(
            "Alfonso on {local} isn’t in your account yet, so it can’t show {name}’s chats and \
             approvals."
        )
    })
}

/// Why the app cannot show a computer's chats and approvals.
pub fn not_paired(name: &str) -> String {
    format!("This app isn’t paired with {name}, so it can’t show its chats and approvals.")
}

/// That the computer `name` takes no apps from this one, `here`, and what
/// changes that there.
pub fn takes_no_apps(name: &str, here: &str) -> String {
    format!(
        "{name} doesn’t let {here} add desktop apps. On {name}, turn on “Add desktop apps” for \
         {here} in Computers."
    )
}

/// The card when the one computer whose chats this app can't open takes no
/// apps from this one: a press on Pair would only be refused.
pub fn gain_after_allowing<'a>(name: &str, here: &str) -> Gain<'a> {
    Gain {
        title: unopened_chats(Some(name)),
        words: Some(takes_no_apps(name, here)),
        note: None,
        action: None,
    }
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
                    "After you confirm, this computer asks you to verify it\u{2019}s you.".into(),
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

pub fn continue_in_setup() -> Line {
    Line {
        words: "Press Continue in Alfonso Setup to finish adding this computer.".into(),
        tone: Tone::Soft,
    }
}

/// Beside the button that opens the approval again.
pub fn continue_here() -> Line {
    Line {
        words: "This computer is in your account now. Continue to connect it with your other computers.".into(),
        tone: Tone::Soft,
    }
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

/// The words on the quiet button that starts the tried way again for a second
/// account, for joining's sign-in only.
pub const SECOND_ACCOUNT_LABEL: &str = "Open a second account anyway";

fn has_account_way_words(way: Way) -> &'static str {
    match way {
        Way::GitHub => "GitHub",
        Way::Google => "Google",
        Way::Apple => "Apple",
        Way::Passkey => "a passkey",
        Way::Email => "a code by email",
    }
}

fn has_account_words(ways: &[Way]) -> String {
    const ALREADY: &str = "This address already has a CortexKit account.";
    let names: Vec<&str> = ways.iter().map(|way| has_account_way_words(*way)).collect();
    let list = match names.split_last() {
        None => return ALREADY.into(),
        Some((last, [])) => (*last).to_owned(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    };
    format!("{ALREADY} Sign in with {list}, as you did before.")
}

fn has_account_parts(ways: &[Way], second_account: bool) -> Vec<Part> {
    let ways_buttons = if ways.is_empty() {
        vec![button(
            "desktop-join-again",
            "Try again",
            Look::Primary,
            Action::Choose,
        )]
    } else {
        ways.iter()
            .map(|way| Button {
                mark: Some(Mark::Way(*way)),
                ..button("desktop-way", way.name(), Look::Plain, Action::Way(*way))
            })
            .collect()
    };
    let buttons = ways_buttons.into_iter().chain([STOP]).collect();
    let second = second_account.then(|| {
        Part::Buttons(vec![button(
            SECOND_ACCOUNT_ID,
            SECOND_ACCOUNT_LABEL,
            Look::Quiet,
            Action::SecondAccount,
        )])
    });
    std::iter::once(line(has_account_words(ways), Tone::Main))
        .chain([Part::Buttons(buttons)])
        .chain(second)
        .collect()
}

/// The parts inside a deletion card's sign-in step. A refusal because the
/// address already has an account shows there in the same form as the sign-in's
/// other refusals, with the ways to try instead and never a second account.
pub fn deletion_sign_in_steps(
    joining: &Joining,
    refusal: Option<&str>,
    has_page: bool,
    copied: bool,
    clock: (i64, Zone),
) -> Vec<Part> {
    match joining {
        Joining::HasAccount { ways, .. } => {
            std::iter::once(line("Nothing was deleted.", Tone::Main))
                .chain(has_account_parts(ways, false))
                .collect()
        }
        other => {
            steps(
                other,
                OwnStanding::Absent,
                false,
                refusal,
                has_page,
                copied,
                clock,
            )
            .1
        }
    }
}

fn retry_when(until: i64, now: i64, zone: Zone) -> String {
    let remaining = until.saturating_sub(now).max(1) as u64;
    if let Some((at, today)) = times::local(until, zone).zip(times::local(now, zone)) {
        let day = times::days_from(today.date_naive(), at.date_naive());
        let clock = at.format("%H:%M");
        if day == 1 {
            return format!("Try again tomorrow at {clock}.");
        }
        if day > 1 {
            let date = times::day_words(&at, today.date_naive());
            return format!("Try again {date} at {clock}.");
        }
        if remaining >= 3_600_000 {
            return format!("Try again at {clock}.");
        }
    }
    match remaining.div_ceil(60_000) {
        1 => "Try again in 1 minute.".into(),
        minutes => format!("Try again in {minutes} minutes."),
    }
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
    clock: (i64, Zone),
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
            "Alfonso can’t keep your sign-in on this computer yet",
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
            silent,
        } => (
            JOIN,
            browser_steps(*way, code, *opened, *silent, *notice, has_page, copied),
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
                    [SIGN_IN]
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
        Joining::Cooldown {
            received,
            until,
            reason,
        } => (
            JOIN,
            [line(reason.words(*until, clock.1), Danger)]
                .into_iter()
                .chain(
                    matches!(reason, WaitReason::Other(_))
                        .then(|| line(retry_when(*until, clock.0.max(*received), clock.1), Main)),
                )
                .chain([Buttons(vec![button(
                    "desktop-join-again",
                    "Try again",
                    Look::Disabled,
                    Action::Choose,
                )])])
                .collect(),
        ),
        Joining::HasAccount { ways, .. } => (JOIN, has_account_parts(ways, true)),
        // This computer's approval was taken, and the account library learns
        // of it at its next status read: the card says what it will say then.
        Joining::Approving { .. } if own == OwnStanding::Approved => installing(),
        Joining::Approving {
            code,
            activate_after_ms,
            terminal_here,
            ..
        } => {
            let mut approve = "Approve this app on your phone, or on a computer in your account, \
                               by typing this code there."
                .to_owned();
            if *terminal_here {
                approve.push_str(
                    " This computer is in your account too, so you can do it in a terminal here:",
                );
            }
            (
                "Waiting for approval",
                [line(approve, Main)]
                    .into_iter()
                    .chain(terminal_here.then_some(Part::Command("ck account devices list")))
                    .chain(code.as_deref().map(|code| Code(grouped(code))))
                    .chain([line(
                        waiting_words("this app", *activate_after_ms, clock.0, clock.1),
                        Quiet,
                    )])
                    .chain((own == OwnStanding::Listed).then(|| {
                        line(
                            "This computer is in your account, so you can approve it below.",
                            Soft,
                        )
                    }))
                    .chain([Buttons(vec![cancel_request(busy)])])
                    .collect(),
            )
        }
        Joining::Unproven(words) => (
            JOIN,
            vec![
                line(words, Danger),
                Buttons(vec![
                    button("desktop-collect", "Try again", Primary, Action::Collect),
                    cancel_request(busy),
                ]),
            ],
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
        Joining::NotOpened(why) => (
            UNREADABLE,
            vec![line(why.words(), Soft), Buttons(vec![REOPEN])],
        ),
        Joining::Unavailable { asking } => (
            UNREADABLE,
            [
                line(key_store_unread(cfg!(target_os = "macos")), Soft),
                Buttons(vec![REOPEN, LEAVE]),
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

    #[test]
    fn shared_permissions_require_confirmed_enrollment() {
        let computers = crate::wire::computers::Inventory::default();
        let signs =
            |state| signs_shared_permissions(state, Some(&computers), None, |_| false, |_| None);
        assert!(!signs(None));
        assert!(!signs(Some(&Joining::NotJoined { ended: None })));
        assert!(!signs(Some(&Joining::Installing)));
        assert!(signs(Some(&Joining::Joined { computers: None })));
        assert!(!signs_shared_permissions(
            Some(&Joining::Joined { computers: None }),
            None,
            None,
            |_| true,
            |_| None
        ));
    }

    /// From Connected Devices 0.1.16 on, a computer says whether it takes the
    /// key of the Alfonso on this one, which then needs no pairing there.
    #[test]
    fn a_computer_that_keeps_this_apps_own_key_needs_no_pairing_with_it() {
        use crate::wire::computers::{Device, Inventory, OurApp};
        let kept = |key: &str| Some(OurApp::Kept(key.into()));
        let signs = |state: Option<&Joining>, said: &[Option<OurApp>], own_key| {
            let devices = said.iter().enumerate().map(|(at, our_app)| Device {
                fingerprint: format!("other-{at}"),
                class: "computer".into(),
                our_app: our_app.clone(),
                ..Device::default()
            });
            let inventory = Inventory {
                devices: devices.collect(),
                ..Inventory::default()
            };
            signs_shared_permissions(state, Some(&inventory), own_key, |_| false, |_| None)
        };
        let joined = Joining::Joined { computers: None };
        for state in [None, Some(&joined)] {
            assert!(signs(state, &[kept("mine")], Some("mine")));
            assert!(signs(state, &[kept("mine"), kept("mine")], Some("mine")));
            for (said, own_key) in [
                (kept("another copy's"), Some("mine")),
                (kept("mine"), None),
                (Some(OurApp::Refused), Some("mine")),
                (Some(OurApp::NoKey), Some("mine")),
                (None, Some("mine")),
            ] {
                assert!(
                    !signs(state, std::slice::from_ref(&said), own_key),
                    "{said:?}"
                );
                assert!(!signs(state, &[kept("mine"), said], own_key));
            }
        }
        assert!(!signs(None, &[], Some("mine")), "nothing to sign for");
    }

    #[test]
    fn every_computer_but_no_phone_needs_pairing_and_a_key_that_can_count() {
        use crate::approval_registration::Permission;
        use crate::wire::computers::{Device, Inventory};
        let devices = [
            ("other", "computer", "verified"),
            ("phone", "phone", "verified"),
            ("gone", "computer", "tombstoned"),
        ];
        let inventory = Inventory {
            devices: devices
                .into_iter()
                .map(|(id, class, trust)| Device {
                    fingerprint: id.to_owned(),
                    class: class.to_owned(),
                    trust: Some(trust.to_owned()),
                    ..Device::default()
                })
                .collect(),
            ..Inventory::default()
        };
        let state = Joining::Joined { computers: None };
        let signs = |paired, status| {
            signs_shared_permissions(
                Some(&state),
                Some(&inventory),
                None,
                |id| id == "other" && paired,
                |id| {
                    assert_eq!(id, "other");
                    status
                },
            )
        };
        assert!(!signs(false, None));
        for status in [
            None,
            Some(Permission::Reading),
            Some(Permission::CheckFailed),
            Some(Permission::Eligible),
        ] {
            assert!(signs(true, status), "{status:?}");
        }
        for status in [
            Permission::Off,
            Permission::Lost,
            Permission::Unverified,
            Permission::RegisteredElsewhere,
            Permission::KeyUnavailable,
            Permission::SetupUnconfirmed,
            Permission::TurnOffUnconfirmed,
        ] {
            assert!(!signs(true, Some(status)), "{status:?}");
        }
        assert!(
            signs(true, Some(Permission::Eligible)),
            "setup made the key count"
        );
    }

    #[test]
    fn the_waiting_card_replaces_its_date_with_each_service_answer() {
        let now = 1_798_500_000_000;
        let cancel = "If you cancel, this device can ask again only after 24 hours.";
        for (activate_after_ms, first) in [
            (
                Some(1_798_741_020_000),
                "If nobody answers, this app joins by itself on 31 Dec at 18:17. ",
            ),
            (
                Some(1_798_654_620_000),
                "If nobody answers, this app joins by itself on 30 Dec at 18:17. ",
            ),
            (
                Some(1_798_741_020_000),
                "If nobody answers, this app joins by itself on 31 Dec at 18:17. ",
            ),
            (
                Some(now),
                "If nobody answers, this app joins by itself soon. ",
            ),
            (None, ""),
        ] {
            let (_, parts) = steps(
                &Joining::Approving {
                    code: Some("418207963551".into()),
                    activate_after_ms,
                    terminal_here: false,
                    own: None,
                },
                OwnStanding::Absent,
                false,
                None,
                false,
                false,
                (now, Zone::Utc),
            );
            assert!(matches!(&parts[1], Part::Code(_)));
            assert!(
                matches!(&parts[2], Part::Line(line) if line.tone == Tone::Quiet && line.words == format!("{first}{cancel}"))
            );
            assert!(matches!(&parts[3], Part::Buttons(_)));
        }
    }

    #[test]
    fn enrollment_cooldown_names_the_exact_next_time_instead_of_a_general_error() {
        let received = 1_798_650_000_000;
        let (_, parts) = steps(
            &Joining::Cooldown {
                received,
                until: 1_798_654_620_000,
                reason: WaitReason::EnrollmentCooldown,
            },
            OwnStanding::Absent,
            false,
            None,
            false,
            false,
            (received, Zone::Utc),
        );
        assert!(
            matches!(&parts[..], [Part::Line(line), Part::Buttons(_)] if line.words == "This app can ask again on 30 Dec at 18:17.")
        );
    }

    /// The account's list with exactly these computers.
    fn listing(computers: &[&Candidate]) -> Computers {
        let mut held = Computers::default();
        held.read = Some(Ok(crate::wire::computers::Candidates {
            registry: "synced".into(),
            devices: computers.iter().copied().cloned().collect(),
            automatic_shares: None,
        }));
        held
    }

    fn label(action: GainAction<'_>) -> String {
        action.label(&match &action {
            GainAction::Pair(one) | GainAction::PairComputers(one) => listing(&[one]),
            GainAction::SignIn | GainAction::Join => Computers::default(),
        })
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
            &listing(&pairable.iter().chain(unpaired).copied().collect::<Vec<_>>()),
        )
    }

    #[test]
    fn computers_account_gain_before_joining() {
        let state = Joining::NotJoined { ended: None };
        assert!(key("i", &state, false, None).is_none());

        for (others, title, words, action) in [
            (
                &[][..],
                "This app shows only the Fonsos on mac-garden.",
                FIRST_ACCOUNT,
                "Sign in or create an account",
            ),
            (
                &["Test VM"][..],
                "This app can’t open the chats on Test VM yet.",
                "Join your account to see Test VM’s chats, permissions and settings too.",
                "Join your account",
            ),
            (
                &["Test VM", "Build box"][..],
                "This app can’t open the chats on your other computers yet.",
                "Join your account to see the chats, permissions and settings of your other computers too.",
                "Join your account",
            ),
        ] {
            let open = gain(&state, "mac-garden", false, others, &[], &[]).unwrap();
            assert_eq!(open.title, title);
            assert_eq!(open.words.as_deref(), Some(words));
            assert_eq!(open.note, None);
            assert_eq!(open.action.map(label).as_deref(), Some(action));
        }
        for in_an_account in [true, false] {
            let offer = || gain(&state, "mac-garden", in_an_account, &[], &[], &[]).unwrap();
            assert_eq!(offer().after_leaving(false).note, None);
            assert_eq!(
                offer().after_leaving(true).note,
                Some(
                    "This app may still be in your account’s list of devices. \
                     You can remove it there."
                )
            );
        }
        let own = gain(&state, "mac-garden", true, &[], &[], &[]).unwrap();
        assert_eq!(
            own.title,
            "This app can’t open the chats on your other computers yet."
        );
        assert_eq!(
            own.action.map(label).as_deref(),
            Some("Join your account"),
            "a computer in an account shows that the person has one"
        );
    }

    #[test]
    fn a_computers_row_says_why_an_app_outside_the_account_shows_nothing_of_it() {
        let says = |state: &Joining| outside_account(state, "Willow", "Birch");
        for ended in [None, Some("The app was removed from your account.")] {
            assert_eq!(
                says(&Joining::NotJoined { ended }).as_deref(),
                Some(
                    "Alfonso on Willow isn’t in your account yet, so it can’t show Birch’s \
                     chats and approvals."
                )
            );
        }
        // The account card shows a joining under way, and what went wrong.
        for state in [
            Joining::AskingKeyStore,
            Joining::Choosing,
            Joining::EmailAddress,
            Joining::Sending,
            Joining::Failed("No answer came.".into()),
            Joining::Approving {
                code: None,
                activate_after_ms: None,
                terminal_here: false,
                own: None,
            },
            Joining::Unproven("Nothing was saved.".into()),
            Joining::Installing,
            Joining::Joined { computers: None },
            Joining::NotOpened(NotOpened::Newer),
            Joining::Unavailable { asking: false },
        ] {
            assert_eq!(says(&state), None, "{state:?}");
        }
        assert_eq!(
            not_paired("Birch"),
            "This app isn’t paired with Birch, so it can’t show its chats and approvals."
        );
    }

    #[test]
    fn computers_account_gain_and_membership_after_joining() {
        let candidate = |name: &str| Candidate {
            name: name.into(),
            fingerprint: format!("key of {name}"),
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
            "This app can’t open the chats on Test VM yet."
        );
        assert_eq!(
            single.words.as_deref(),
            Some("Pair this app with Test VM to see its chats, permissions and settings too.")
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
            several.title,
            "This app can’t open the chats on your other computers yet."
        );
        assert_eq!(
            several.words.as_deref(),
            Some(
                "Pair this app with a computer, in its row, to see its chats, permissions and settings too."
            )
        );
        assert!(several.action.is_none());
        // A computer that isn't paired with this one yet comes first itself,
        // and only where the app has no computer to be paired with.
        let first = gain(&state, "mac-garden", false, &[], &[], &[&vm]).unwrap();
        assert_eq!(first.title, "This app can’t open the chats on Test VM yet.");
        assert_eq!(
            first.words.as_deref(),
            Some("Pair with Test VM to see its chats, permissions and settings too.")
        );
        assert_eq!(
            first.action.map(label).as_deref(),
            Some("Pair with Test VM")
        );
        assert!(matches!(first.action, Some(GainAction::PairComputers(_))));
        let choice = gain(&state, "mac-garden", false, &[], &[], &[&vm, &other]).unwrap();
        assert_eq!(
            choice.title,
            "This app can’t open the chats on your other computers yet."
        );
        assert_eq!(
            choice.words.as_deref(),
            Some(
                "Pair with a computer, in its row, to see its chats, permissions and settings too."
            )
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
