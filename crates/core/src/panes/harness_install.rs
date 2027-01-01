//! What is said about the programs some sign-ins, chats and models work
//! through, such as Claude Code: the dialog that installs one, the small
//! question that removes CortexKit's own copy, and the line each place that
//! needs a program shows while it isn't ready.
//!
//! Which sign-in needs which program, and how each stands, comes only from
//! Third-Party Harnesses' rows ([`Programs`]). This file knows what the
//! programs are called and what the person reads.
//!
//! Nothing here decides to install anything. Every line that offers it opens
//! the dialog, and only its Install sends anything.

use crate::wire::harness_programs::{
    ANTIGRAVITY, CLAUDE_CODE, Label, OPENCODE, PI, Program, Programs, ReasonCode, Source, State,
    Trouble, Why, Write, of_chat,
};
use crate::wire::outbox::NeedsProgram;

#[cfg(test)]
mod tests;

pub const NOT_NOW: &str = "Not now";
pub const INSTALL: &str = "Install";
pub const CLOSE: &str = "Close";
pub const DONE: &str = "Done";
pub const TRY_AGAIN: &str = "Try again";
pub const CANCEL: &str = "Cancel";
pub const REMOVE: &str = "Remove";
pub const OPEN_UPDATES: &str = "Open Updates";
pub const OPEN_SETTINGS: &str = "Open settings";
pub const CHECK_CORTEXKIT: &str = "Check CortexKit…";
/// The button beside a line that says a program is missing.
pub const INSTALL_MORE: &str = "Install…";
/// The same for a copy of the person's own that CortexKit doesn't use yet:
/// their program is there, and only what CortexKit adds to it is missing.
pub const SET_UP: &str = "Set up";
pub const SET_UP_MORE: &str = "Set up…";
/// The same after an installation that failed.
pub const TRY_AGAIN_MORE: &str = "Try again…";
pub const REMOVE_MORE: &str = "Remove…";
/// The heading of the programs on Third-Party Harnesses' settings page.
pub const PROGRAMS: &str = "Programs";
const GOES_ON: &str = "It goes on when you close this.";
pub(super) const STARTING: &str = "Starting…";
const CHECKING: &str = "Checking…";
/// About a program CortexKit can't install. Except for Pi ([`cant_install`]),
/// nothing tells the person to install it by hand: an older Third-Party
/// Harnesses neither finds such a copy nor starts it.
const CANT_INSTALL: &str = "CortexKit can’t install it in this version yet.";

/// What a program is called and who makes it.
struct Known {
    name: &'static str,
    /// What the sign-in is that works only through it, after "Your" or "A".
    /// Empty for a program that isn’t tied to one sign-in.
    sign_in: &'static str,
    /// What the maker's own words for it are, after its name.
    is: &'static str,
    /// Whose terms apply, and where they stand.
    terms: Option<(&'static str, &'static str)>,
    /// What can be used once it is ready, for someone who has the sign-in.
    /// Empty for a program that isn’t tied to one sign-in.
    models: &'static str,
}

fn known(harness: &str) -> Option<Known> {
    Some(match harness {
        CLAUDE_CODE => Known {
            name: "Claude Code",
            sign_in: "Claude subscription",
            is: "Anthropic’s own program",
            terms: Some((
                "Anthropic’s terms",
                "https://code.claude.com/docs/en/legal-and-compliance",
            )),
            models: "Your Claude models",
        },
        ANTIGRAVITY => Known {
            name: "Antigravity",
            sign_in: "Google sign-in",
            is: "Google’s own agent program",
            terms: Some(("Google’s terms", "https://antigravity.google/terms")),
            models: "Your Google models",
        },
        OPENCODE => Known {
            name: "OpenCode 2",
            sign_in: "",
            is: "",
            terms: None,
            models: "",
        },
        PI => Known {
            name: "Pi",
            sign_in: "",
            is: "",
            terms: None,
            models: "",
        },
        _ => return None,
    })
}

/// What a person calls the program. One this app has no name for is left
/// out of every place.
pub fn name(harness: &str) -> Option<&'static str> {
    known(harness).map(|known| known.name)
}

/// The program a chat runs in, by the name its chats carry, when this app
/// can say anything about it.
pub fn chat_program(chat: &str) -> Option<&'static str> {
    of_chat(chat).filter(|harness| name(harness).is_some())
}

/// Bytes in whole megabytes, as the download pages of the makers count them.
/// A total never reads as 0.
pub(super) fn total_mb(bytes: u64) -> u64 {
    bytes.div_ceil(1_000_000)
}

/// How far an installation is, in words and as a share for the bar. The
/// share is none until the size is known.
pub fn progress(row: &Program) -> (String, Option<f32>) {
    let got = row.received_bytes.unwrap_or(0);
    match row.total_bytes.filter(|total| *total > 0) {
        _ if got == 0 => (STARTING.into(), Some(0.)),
        Some(total) if got >= total => (CHECKING.into(), Some(1.)),
        Some(total) => (
            format!("{} of {} MB", got / 1_000_000, total_mb(total)),
            Some(got as f32 / total as f32),
        ),
        None => (format!("{} MB", got / 1_000_000), None),
    }
}

/// What an installation is called while it runs: a copy of the person's own
/// is there already and only gets what CortexKit adds.
fn doing(row: Option<&Program>) -> &'static str {
    match row.and_then(|row| row.source) {
        Some(Source::Person) => "Setting up",
        _ => "Installing",
    }
}

/// "Installing Claude Code, 84 of 231 MB", for the places that show a line.
pub(super) fn installing(name: &str, row: Option<&Program>) -> String {
    let does = doing(row);
    let far = row.map(progress).map(|(words, _)| words);
    match far.as_deref() {
        None | Some(STARTING) => format!("{does} {name}…"),
        Some(CHECKING) => format!("{does} {name}, almost done"),
        Some(far) => format!("{does} {name}, {far}"),
    }
}

/// The size of a download, set into a sentence: ", 16 MB,", or nothing when
/// it isn't known.
fn sized(row: Option<&Program>) -> String {
    row.and_then(|row| row.download_bytes)
        .filter(|bytes| *bytes > 0)
        .map(|bytes| format!(", {} MB,", total_mb(bytes)))
        .unwrap_or_default()
}

pub(super) fn couldnt(name: &str) -> String {
    format!("{name} couldn’t be installed")
}

/// [`couldnt`] for `row`: a copy of the person's own is there all the same.
pub(super) fn couldnt_row(name: &str, row: &Program) -> String {
    match row.source {
        Some(Source::Person) => format!("{name} couldn’t be set up"),
        _ => couldnt(name),
    }
}

/// "a" or "an" before `name`.
fn article(name: &str) -> &'static str {
    match name.chars().next() {
        Some('A' | 'E' | 'I' | 'O' | 'U') => "an",
        _ => "a",
    }
}

/// What helps with a program CortexKit can't install. It has no Pi of its own
/// and uses the one the person installs.
fn cant_install(harness: &str) -> &'static str {
    match harness {
        PI => "CortexKit uses the Pi that you install yourself.",
        _ => CANT_INSTALL,
    }
}

/// A served sentence as the end of one of the app's: without its full stop,
/// and none for an empty one.
fn served(reason: Option<&str>) -> Option<&str> {
    reason
        .map(|reason| reason.trim().trim_end_matches('.'))
        .filter(|reason| !reason.is_empty())
}

/// "… doesn’t work with CortexKit: ‹reason›.", or without the reason.
fn doesnt_work(what: &str, reason: Option<&str>) -> String {
    match served(reason) {
        Some(reason) => format!("{what} doesn’t work with CortexKit: {reason}."),
        None => format!("{what} doesn’t work with CortexKit."),
    }
}

/// Whether `row` is the OpenCode of before: another program than the one its
/// row is about, not a copy of that one that broke.
fn is_opencode_1(row: &Program) -> bool {
    let version = row.version.as_deref();
    row.harness == OPENCODE && version.is_some_and(|version| version.starts_with("1."))
}

/// The line over the question at the end of a sign-in, by the name the
/// provider gave for the account.
pub fn signed_in(name: Option<&str>) -> String {
    match name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => format!("Signed in as {name}."),
        None => "Signed in.".into(),
    }
}

/// What a button of the dialog does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Closes the dialog, whatever its label.
    Close,
    /// Installs the program: the one press that sends it.
    Install,
    /// Removes CortexKit's own copy.
    Remove,
    /// Settings' Updates page.
    Updates,
    /// Third-Party Harnesses' settings page.
    Settings,
    /// The doctor.
    Doctor,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: &'static str,
    pub act: Act,
}

const fn button(label: &'static str, act: Act) -> Button {
    Button { label, act }
}

/// The first line of a page with [`Page::cannot_ask`], as every place says it.
pub const CANNOT_ASK: &str =
    "This computer can’t ask you to verify it’s you, so nothing was changed.";

/// A page of the dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub title: String,
    /// The page's sentences, each a paragraph.
    pub lines: Vec<String>,
    /// Whose terms apply, and their page, where the page asks.
    pub terms: Option<(&'static str, &'static str)>,
    /// How much is done, for the bar, while it installs: none when the size
    /// isn't known.
    pub bar: Option<Option<f32>>,
    /// The reason as the service wrote it, in quiet type.
    pub quiet: Option<String>,
    /// In the order they stand, the last one the main one.
    pub buttons: Vec<Button>,
    /// Return presses the main button from anywhere on the page. It never
    /// does where a press installs or removes something.
    pub return_presses: bool,
    /// What the page says changes by itself, so a screen reader says it.
    pub live: bool,
    /// The first line says that this computer can't ask whether it's the
    /// person, so the way to set that up stands under it.
    pub cannot_ask: bool,
}

impl Page {
    fn new(title: String, lines: Vec<String>, buttons: Vec<Button>) -> Self {
        Self {
            title,
            lines,
            terms: None,
            bar: None,
            quiet: None,
            buttons,
            return_presses: false,
            live: false,
            cannot_ask: false,
        }
    }

    /// What the dialog shows in the frame in which it closes, once nothing
    /// is left to ask.
    pub fn gone() -> Self {
        Self::new(String::new(), Vec::new(), vec![button(CLOSE, Act::Close)])
    }
}

/// Why the dialog stands open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Opening {
    /// For a sign-in the person has, which "Your Claude subscription" then
    /// speaks of. From a chat, a hire or the settings nobody knows whether
    /// they have one.
    pub signed_in: bool,
    /// It asks also over an installation that failed before: at the end of a
    /// sign-in the question comes first, not an old failure.
    pub fresh: bool,
}

/// The page that says how installing `harness` stands. None for a program
/// this app has no name for.
pub fn install_page(harness: &str, programs: &Programs, opening: Opening) -> Option<Page> {
    let known = known(harness)?;
    let name = known.name;
    let row = programs.row(harness);
    if row.is_some_and(|row| row.switched_off) {
        return Some(off_page(name));
    }
    if programs.sending(harness) == Some(Write::Install) {
        return Some(installs(name, None));
    }
    if let Some((Write::Install, trouble)) = programs.trouble(harness) {
        return Some(stopped(name, trouble));
    }
    Some(match row {
        Some(row) if row.settings_copy_fails() => cant_start(
            name,
            Why::HarnessBroken,
            row.reason.as_deref().unwrap_or_default(),
        ),
        Some(row) if row.state == State::Installing => installs(name, Some(row)),
        Some(row) if row.state == State::Ready => Page {
            return_presses: true,
            live: true,
            ..Page::new(
                format!("{name} is ready"),
                vec![if opening.signed_in && !known.models.is_empty() {
                    format!("{} can be used now.", known.models)
                } else {
                    "Chats can run in it now.".into()
                }],
                vec![button(DONE, Act::Close)],
            )
        },
        Some(row) if row.state == State::Failed && !opening.fresh => failed(name, row),
        row => asks(&known, row, opening.signed_in),
    })
}

fn installs(name: &str, row: Option<&Program>) -> Page {
    let (words, share) = row.map_or((STARTING.into(), Some(0.)), progress);
    Page {
        bar: Some(share),
        quiet: Some(GOES_ON.into()),
        live: true,
        ..Page::new(
            format!("{} {name}…", doing(row)),
            vec![words],
            vec![button(CLOSE, Act::Close)],
        )
    }
}

/// A program with its version: "Pi 1.11.0", and "OpenCode 2.5.1" where the name
/// ends in the number that the version begins with.
fn with_version(name: &str, version: &str) -> String {
    let plain = name.rsplit_once(' ').and_then(|(plain, number)| {
        let rest = version.strip_prefix(number)?;
        rest.starts_with('.').then_some(plain)
    });
    format!("{} {version}", plain.unwrap_or(name))
}

fn asks(known: &Known, row: Option<&Program>, signed_in: bool) -> Page {
    let name = known.name;
    let size = sized(row);
    if let Some(own) = row.filter(|row| row.own_unused()) {
        let theirs = match &own.version {
            Some(version) => with_version(name, version),
            None => name.to_owned(),
        };
        return Page {
            terms: known.terms,
            ..Page::new(
                format!("Set up your {name} for CortexKit?"),
                vec![
                    format!("{theirs} is on this computer, and CortexKit doesn’t use it yet."),
                    format!(
                        "CortexKit downloads what it adds{size} and keeps it for itself. Your \
                         {name} stays as it is."
                    ),
                ],
                vec![button(NOT_NOW, Act::Close), button(SET_UP, Act::Install)],
            )
        };
    }
    let downloads =
        format!("CortexKit downloads a version it has tested{size} and keeps it for itself.");
    let broken = row.filter(|row| row.state == State::NeedsUpdate);
    let (title, first, second) = match broken {
        Some(row) if is_opencode_1(row) => (
            format!("Install {name}?"),
            format!("This computer has OpenCode 1, and CortexKit needs {name}."),
            format!("{downloads} Your OpenCode 1 and its chats stay as they are."),
        ),
        Some(row) => {
            let theirs = match &row.version {
                Some(version) => format!("Your {}", with_version(name, version)),
                None => format!("Your {name}"),
            };
            (
                format!("Install {} {name} that works?", article(name)),
                doesnt_work(&theirs, row.reason.as_deref()),
                format!("{downloads} Yours stays as it is."),
            )
        }
        None => {
            let only = if known.sign_in.is_empty() {
                format!("Some chats run only in {name}.")
            } else {
                let whose = if signed_in { "Your" } else { "A" };
                format!(
                    "{whose} {} works only through {name}, {}.",
                    known.sign_in, known.is
                )
            };
            (
                format!("Install {name}?"),
                format!("{only} It isn’t on this computer yet."),
                downloads,
            )
        }
    };
    Page {
        terms: known.terms,
        ..Page::new(
            title,
            vec![first, second],
            vec![button(NOT_NOW, Act::Close), button(INSTALL, Act::Install)],
        )
    }
}

/// A successful install can't override the person's choice to disable a program.
fn off_page(name: &str) -> Page {
    Page::new(
        format!("{name} is switched off"),
        Vec::new(),
        vec![
            button(CLOSE, Act::Close),
            button(OPEN_SETTINGS, Act::Settings),
        ],
    )
}

/// For the person's own Pi, the service explains what prevented setup
/// instead of giving a download failure code.
fn pi_problem(row: &Program) -> Option<&str> {
    (row.harness == PI
        && row.source == Some(Source::Person)
        && row.state == State::Failed
        && row.reason_code.is_none())
    .then_some(row.reason.as_deref())
    .flatten()
    .map(str::trim)
    .filter(|words| !words.is_empty())
}

/// An installation that failed, by the reason the row gives.
fn failed(name: &str, row: &Program) -> Page {
    if let Some(why) = pi_problem(row) {
        let mut buttons = vec![button(CLOSE, Act::Close)];
        if row.can_install() {
            buttons.push(button(TRY_AGAIN, Act::Install));
        }
        return Page {
            live: true,
            ..Page::new(couldnt_row(name, row), vec![why.to_owned()], buttons)
        };
    }
    let code = row.reason_code.unwrap_or(ReasonCode::Internal);
    let sentence = match code {
        ReasonCode::DownloadFailed => match row.connection.as_deref() {
            Some("proxy_unreachable") => "The proxy didn’t answer. Check its address.",
            Some("proxy_refused") => {
                "The proxy refused the connection to the publisher. Check with your network administrator."
            }
            Some("proxy_wants_sign_in") => {
                "The proxy requires a sign-in. Check with your network administrator."
            }
            Some("tls_untrusted") => {
                "This computer doesn’t trust the certificate for the download. Check with your network administrator."
            }
            Some("tls_expired") => {
                "The certificate isn’t valid at this time. Check this computer’s clock."
            }
            Some("tls_wrong_host") => {
                "The certificate belongs to a different address. Check whether the network needs a sign-in."
            }
            _ => "The download didn’t finish. Check the internet connection, then try again.",
        },
        ReasonCode::ChecksumMismatch => {
            "What arrived isn’t the version CortexKit tested, so it wasn’t installed. Try again."
        }
        ReasonCode::DiskFull => "This computer’s disk is full. Make some room, then try again.",
        ReasonCode::DoesntStart => "It was downloaded, but it doesn’t start on this computer.",
        ReasonCode::TookTooLong => {
            "The program didn’t answer in time. Close other programs and try again."
        }
        ReasonCode::UnsafePath => RECORD_DAMAGED,
        ReasonCode::Internal => WENT_WRONG,
    };
    let other = match code {
        ReasonCode::UnsafePath => button(CHECK_CORTEXKIT, Act::Doctor),
        _ => button(TRY_AGAIN, Act::Install),
    };
    Page {
        quiet: row
            .reason
            .as_deref()
            // A connection diagnostic can include the proxy address.
            .filter(|_| code != ReasonCode::DownloadFailed || row.connection.is_none())
            .filter(|_| code != ReasonCode::TookTooLong)
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .map(str::to_owned),
        live: true,
        ..Page::new(
            couldnt_row(name, row),
            vec![sentence.into()],
            vec![button(CLOSE, Act::Close), other],
        )
    }
}

const WENT_WRONG: &str = "Something went wrong on this computer. Try again.";
const RECORD_DAMAGED: &str = "CortexKit can’t read its record of installed programs.";

/// Why an installation that was asked for came to nothing, in one line for a
/// place that shows no page of the dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub says: String,
    /// Whether trying again can help.
    pub again: bool,
    pub cannot_ask: bool,
}

/// How installing `harness` came to nothing, with the dialog's sentences.
pub fn failure(harness: &str, programs: &Programs) -> Failure {
    let name = name(harness).unwrap_or(harness);
    let page = match (programs.trouble(harness), programs.row(harness)) {
        (_, Some(row)) if row.switched_off => off_page(name),
        (Some((Write::Install, trouble)), _) => stopped(name, trouble),
        (_, Some(row)) if row.settings_copy_fails() => cant_start(
            name,
            Why::HarnessBroken,
            row.reason.as_deref().unwrap_or_default(),
        ),
        (_, Some(row)) if row.state == State::Failed => failed(name, row),
        // The installation is gone without a word about why.
        _ => {
            return Failure {
                says: WENT_WRONG.into(),
                again: true,
                cannot_ask: false,
            };
        }
    };
    Failure {
        again: page.buttons.iter().any(|button| button.act == Act::Install),
        cannot_ask: page.cannot_ask,
        // A refusal this app has no sentence for says only the title and the
        // service's own words.
        says: if page.lines.is_empty() {
            let served = page.quiet.map(|words| format!(" {words}"));
            format!("{}.{}", page.title, served.unwrap_or_default())
        } else {
            page.lines.join(" ")
        },
    }
}

/// A press on Install that didn't start anything.
fn stopped(name: &str, trouble: &Trouble) -> Page {
    let sentence = match trouble {
        Trouble::Refused(refusal) => return cant_start(name, refusal.why, &refusal.message),
        Trouble::NotSent(words) => words.clone(),
        Trouble::NothingCame => "CortexKit didn’t answer, and nothing was installed.".into(),
        Trouble::NobodyKnows => format!(
            "CortexKit didn’t answer, so {name} may be installing already. Trying again doesn’t \
             start it twice."
        ),
    };
    Page {
        live: true,
        ..Page::new(
            couldnt(name),
            vec![sentence],
            vec![button(CLOSE, Act::Close), button(TRY_AGAIN, Act::Install)],
        )
    }
}

fn cant_start(name: &str, why: Why, message: &str) -> Page {
    let close = button(CLOSE, Act::Close);
    let again = Some(button(TRY_AGAIN, Act::Install));
    let (sentence, other) = match why {
        Why::NoList => (
            "CortexKit doesn’t have its list of tested versions yet. Check the internet \
             connection, then try again."
                .into(),
            again,
        ),
        Why::Busy => (
            format!("{name} is in use right now. Try again in a moment."),
            again,
        ),
        Why::AlreadyAsking => (
            format!("A request to install {name} is already open. Answer it first."),
            None,
        ),
        Why::TooManyQuestions => ("Answer one of the open requests first.".into(), again),
        Why::Unanswered => ("The request closed before you answered.".into(), again),
        Why::UpdateRequired => (
            "This needs a newer CortexKit.".into(),
            Some(button(OPEN_UPDATES, Act::Updates)),
        ),
        Why::UnsupportedPlatform => (
            format!("There is no {name} for this kind of computer."),
            None,
        ),
        Why::HarnessBroken => (
            doesnt_work(&format!("The {name} named in the settings"), Some(message)),
            Some(button(OPEN_SETTINGS, Act::Settings)),
        ),
        Why::RecordDamaged => (
            RECORD_DAMAGED.into(),
            Some(button(CHECK_CORTEXKIT, Act::Doctor)),
        ),
        Why::Declined => (
            "Verifying it’s you didn’t complete, so nothing was installed.".into(),
            again,
        ),
        Why::CannotAsk => (CANNOT_ASK.into(), again),
        // The title says all there is to say; the service's own words stand
        // under it.
        Why::Other => (String::new(), again),
    };
    let lines = Some(sentence).filter(|line| !line.is_empty());
    Page {
        quiet: (why == Why::Other)
            .then(|| message.trim().to_owned())
            .filter(|message| !message.is_empty()),
        live: true,
        cannot_ask: why == Why::CannotAsk,
        ..Page::new(
            couldnt(name),
            lines.into_iter().collect(),
            [close].into_iter().chain(other).collect(),
        )
    }
}

/// The question before CortexKit's own copy is removed, and what came of it.
/// None once the copy is gone, when the question closes.
pub fn remove_page(harness: &str, programs: &Programs) -> Option<Page> {
    let name = name(harness)?;
    if programs.sending(harness) == Some(Write::Remove) {
        return Some(Page {
            live: true,
            ..Page::new(
                format!("Removing CortexKit’s {name}…"),
                Vec::new(),
                vec![button(CLOSE, Act::Close)],
            )
        });
    }
    if let Some((Write::Remove, trouble)) = programs.trouble(harness) {
        let sentence = match trouble {
            Trouble::Refused(refusal) => match refusal.why {
                Why::Busy => format!("{name} is in use right now. Try again in a moment."),
                Why::RecordDamaged => RECORD_DAMAGED.into(),
                Why::Declined => {
                    "Verifying it’s you didn’t complete, so nothing was removed.".into()
                }
                Why::CannotAsk => CANNOT_ASK.into(),
                _ => refusal.message.trim().to_owned(),
            },
            Trouble::NotSent(words) => words.clone(),
            Trouble::NothingCame => "CortexKit didn’t answer, and nothing was removed.".into(),
            Trouble::NobodyKnows => "CortexKit didn’t answer, so it may be removed already.".into(),
        };
        let other = match trouble {
            Trouble::Refused(refusal) if refusal.why == Why::RecordDamaged => {
                button(CHECK_CORTEXKIT, Act::Doctor)
            }
            _ => button(TRY_AGAIN, Act::Remove),
        };
        return Some(Page {
            live: true,
            cannot_ask: matches!(trouble,
                Trouble::Refused(refusal) if refusal.why == Why::CannotAsk),
            ..Page::new(
                format!("CortexKit’s {name} couldn’t be removed"),
                vec![sentence],
                vec![button(CLOSE, Act::Close), other],
            )
        });
    }
    programs.row(harness).filter(|row| removable(row))?;
    Some(Page::new(
        format!("Remove CortexKit’s {name}?"),
        vec!["Chats that run in it can’t go on until it’s installed again.".into()],
        vec![button(CANCEL, Act::Close), button(REMOVE, Act::Remove)],
    ))
}

fn removable(row: &Program) -> bool {
    row.source == Some(Source::Thalamus) && matches!(row.state, State::Ready | State::NeedsUpdate)
}

/// What the button beside a line does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Opens {
    /// The dialog that installs the program.
    Install,
    /// The question that removes CortexKit's own copy.
    Remove,
    /// Third-Party Harnesses' settings page.
    Settings,
}

/// The line a place shows about a program that isn't ready, and the button
/// beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    pub button: Option<(String, Opens)>,
    /// An installation runs, so the words change by themselves.
    pub runs: bool,
}

/// The line for `row`, which isn't ready: `missing` says that it isn't on
/// this computer, `unused` that the person's own copy isn't set up yet, and
/// `broken` that its copy doesn't work. None for one that is ready, or in a
/// state this app doesn't know.
fn line(
    row: &Program,
    programs: &Programs,
    missing: String,
    unused: String,
    broken: String,
) -> Option<Line> {
    let name = name(&row.harness)?;
    if row.switched_off {
        return Some(Line {
            words: format!("{name} is switched off."),
            button: Some((OPEN_SETTINGS.into(), Opens::Settings)),
            runs: false,
        });
    }
    if row.state == State::Installing || programs.sending(&row.harness) == Some(Write::Install) {
        return Some(Line {
            words: installing(name, (row.state == State::Installing).then_some(row)),
            button: None,
            runs: true,
        });
    }
    let offers = |label: &str| {
        row.can_install()
            .then(|| (label.to_owned(), Opens::Install))
    };
    let (words, button) = match row.state {
        State::Ready | State::Installing | State::Unknown => return None,
        _ if row.settings_copy_fails() => {
            (broken, Some((OPEN_SETTINGS.to_owned(), Opens::Settings)))
        }
        State::Failed => (
            pi_problem(row).map_or_else(|| format!("{}.", couldnt_row(name, row)), str::to_owned),
            offers(TRY_AGAIN_MORE),
        ),
        State::NotInstalled if row.own_unused() => (unused, offers(SET_UP_MORE)),
        State::NotInstalled => (missing, offers(INSTALL_MORE)),
        State::NeedsUpdate => (broken, offers(INSTALL_MORE)),
    };
    Some(Line {
        words,
        button,
        runs: false,
    })
}

/// The line under the sign-in kept as `vault_id`, a sign-in of this
/// computer. None where it needs no program, where its program is ready, and
/// where the service doesn't say.
pub fn sign_in_line(programs: &Programs, vault_id: &str) -> Option<Line> {
    let row = programs.needed_by(vault_id)?;
    let name = name(&row.harness)?;
    line(
        row,
        programs,
        format!("Needs {name}, which isn’t on this computer."),
        format!("Needs {name}, and yours isn’t set up for CortexKit yet."),
        format!("Needs {name}, and the one on this computer doesn’t work with CortexKit."),
    )
}

/// The program the sign-in kept as `vault_id` needs, when the end of that
/// sign-in should ask to install it, or show that it is being installed.
pub fn asked_after_sign_in<'a>(programs: &'a Programs, vault_id: &str) -> Option<&'a str> {
    let row = programs.needed_by(vault_id)?;
    name(&row.harness)?;
    (!row.switched_off && (row.can_install() || row.state == State::Installing))
        .then_some(row.harness.as_str())
}

/// What the hire form says under the model, when the program it would run in
/// (`harness`, by the name chats carry) isn't ready.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HireLine {
    pub line: Line,
    /// Why Hire is off, for the form's foot.
    pub foot: String,
}

pub fn hire_line(programs: &Programs, chat: &str) -> Option<HireLine> {
    // A service that doesn't say which sign-ins its programs serve is an
    // older one, whose other answers this form doesn't lean on either.
    if !programs.names_sign_ins() {
        return None;
    }
    let harness = chat_program(chat)?;
    let row = programs.row(harness)?;
    let name = name(harness)?;
    let cant = if row.installable() {
        String::new()
    } else {
        format!(" {}", cant_install(harness))
    };
    let update = if row.installable() {
        ""
    } else {
        " Update it first."
    };
    let line = line(
        row,
        programs,
        format!("Runs in {name}, which isn’t on this computer.{cant}"),
        format!("Runs in {name}, and yours isn’t set up for CortexKit yet."),
        format!(
            "Runs in {name}, and the one on this computer doesn’t work with CortexKit.{update}"
        ),
    )?;
    Some(HireLine {
        line,
        foot: format!("{name} isn’t ready on this computer yet."),
    })
}

/// How a message refused over its chat's program stands, in place of what an
/// unsent message says otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InChat {
    pub words: String,
    /// The runner's own sentence, for a program that is there and doesn't
    /// work.
    pub reason: Option<String>,
    pub act: Option<(String, ChatAct)>,
    /// Nothing is wrong any more, or something is being done about it.
    pub calm: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatAct {
    Install,
    Settings,
    /// Sends the words again, as a new message.
    SendAgain,
}

/// Where the chat of a refused message runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At<'a> {
    Here,
    /// On a paired computer, by its name when known.
    Computer(Option<&'a str>),
}

/// How a message stands that was refused because `chat`, the program its
/// chat runs in, isn't installed or doesn't work (`needs`). `checked` says
/// whether the program was looked at since the refusal: what was read before
/// it can't say that all is well. None for a program this app can't name.
pub fn in_chat(
    chat: &str,
    needs: &NeedsProgram,
    programs: &Programs,
    checked: bool,
    at: At<'_>,
) -> Option<InChat> {
    let harness = chat_program(chat)?;
    let name = name(harness)?;
    let reason = needs.broken.then(|| needs.reason.clone()).flatten();
    if let At::Computer(computer) = at {
        // That computer is often a server without a screen, where nobody can
        // open Alfonso, so the line names the command, too. It stands last
        // and without a full stop, to be copied as it is.
        let on = computer.unwrap_or("the other computer");
        return Some(InChat {
            words: if needs.switched_off {
                format!(
                    "{name} is switched off on {on}. Turn it on there in Settings → Third-Party Harnesses."
                )
            } else if needs.broken {
                format!(
                    "{name} on {on} doesn’t work with CortexKit. Look at it there in Alfonso, or in a terminal there: ck harness status"
                )
            } else if harness == PI {
                format!(
                    "{name} isn’t on {on}. Install {name} there, then run in a terminal there: ck harness install {harness}"
                )
            } else {
                format!(
                    "{name} isn’t on {on}. Install it there in Alfonso, or in a terminal there: ck harness install {harness}"
                )
            },
            reason: reason.filter(|_| !needs.switched_off),
            act: None,
            calm: false,
        });
    }
    let row = programs.row(harness);
    if row.is_some_and(|row| row.switched_off)
        || (needs.switched_off && (!checked || row.is_none()))
    {
        return Some(InChat {
            words: format!("{name} is switched off."),
            reason: None,
            act: Some((OPEN_SETTINGS.into(), ChatAct::Settings)),
            calm: false,
        });
    }
    if checked && row.is_some_and(Program::ready) {
        return Some(InChat {
            words: format!("{name} is ready."),
            reason: None,
            act: Some(("Send again".into(), ChatAct::SendAgain)),
            calm: true,
        });
    }
    // The dialog's Install says why where it can't help, so a program whose
    // row wasn't read yet offers it too.
    let can = programs.installable(harness);
    let own = row.is_some_and(Program::own_unused);
    let does = if own { SET_UP } else { INSTALL };
    let install = || can.then(|| (format!("{does} {name}…"), ChatAct::Install));
    let unused =
        || format!("Your {name} isn’t set up for CortexKit yet, so this chat can’t go on.");
    let missing = || {
        if can {
            format!("{name} isn’t on this computer, so this chat can’t go on.")
        } else {
            format!(
                "{name} isn’t on this computer, so this chat can’t go on. {}",
                cant_install(harness)
            )
        }
    };
    let broken = || format!("{name} on this computer doesn’t work with CortexKit.");
    let known = row
        .filter(|row| !matches!(row.state, State::Ready | State::Unknown))
        .and_then(|row| Some((row, line(row, programs, missing(), unused(), broken())?)));
    Some(match known {
        Some((_, line)) if line.runs => InChat {
            words: line.words,
            reason: None,
            act: None,
            calm: true,
        },
        Some((row, line)) => InChat {
            reason: reason.filter(|_| line.words == broken()),
            act: match line.button {
                Some((label, Opens::Settings)) => Some((label, ChatAct::Settings)),
                // After a failure the button says so; else it names what
                // it installs.
                Some((label, _)) if row.state == State::Failed => Some((label, ChatAct::Install)),
                Some(_) => install(),
                None => None,
            },
            words: line.words,
            calm: false,
        },
        None => InChat {
            words: if needs.broken { broken() } else { missing() },
            reason,
            act: install(),
            calm: false,
        },
    })
}

/// One program on Third-Party Harnesses' settings page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub harness: String,
    pub name: &'static str,
    /// Its version, how CortexKit finds it and whose copy it is, in one line.
    pub facts: String,
    /// It doesn't work, or its installation failed.
    pub warns: bool,
    /// An installation runs, so the facts change by themselves.
    pub runs: bool,
    pub buttons: Vec<(String, Opens)>,
}

/// The programs in the order the service lists them.
pub fn rows(programs: &Programs) -> Vec<Row> {
    programs
        .rows()
        .unwrap_or_default()
        .iter()
        .filter_map(|row| settings_row(row, programs))
        .collect()
}

fn settings_row(row: &Program, programs: &Programs) -> Option<Row> {
    let name = name(&row.harness)?;
    let sending = programs.sending(&row.harness);
    let runs = row.state == State::Installing || sending == Some(Write::Install);
    let mut facts: Vec<String> = Vec::new();
    let mut warns = false;
    let whose = match row.source {
        Some(Source::Person) => Some("Yours"),
        Some(Source::Thalamus) => Some("CortexKit’s"),
        Some(Source::Config) => Some("Named in the settings"),
        Some(Source::Unknown) | None => None,
    };
    let fails = |reason: Option<&str>| match served(reason) {
        Some(reason) => format!("Doesn’t work: {reason}"),
        None => "Doesn’t work".into(),
    };
    if runs {
        let far = (row.state == State::Installing).then(|| progress(row).0);
        facts.push(match far.as_deref() {
            None | Some(STARTING) => format!("{}…", doing(Some(row))),
            Some(CHECKING) => format!("{}, almost done", doing(Some(row))),
            Some(far) => format!("{}, {far}", doing(Some(row))),
        });
    } else {
        match row.state {
            State::NotInstalled if row.own_unused() => {
                facts.extend(row.version.clone());
                facts.push("Not set up for CortexKit yet".into());
                facts.extend(whose.map(str::to_owned));
            }
            State::NotInstalled => facts.push("Not on this computer".into()),
            State::Failed if !row.settings_copy_fails() => {
                warns = true;
                facts.push(pi_problem(row).unwrap_or("Couldn’t be installed").into());
            }
            State::Ready | State::NeedsUpdate | State::Failed => {
                facts.extend(row.version.clone());
                if row.state == State::Ready {
                    facts.extend(match row.label {
                        Some(Label::Verified) => Some("Tested".to_owned()),
                        Some(Label::NotVerifiedYet) => Some("Not tested yet".to_owned()),
                        Some(Label::KnownBroken) => {
                            warns = true;
                            Some(fails(row.reason.as_deref()))
                        }
                        Some(Label::Unknown) | None => None,
                    });
                } else {
                    warns = true;
                    facts.push(fails(row.reason.as_deref()));
                }
                facts.extend(whose.map(str::to_owned));
                if facts.is_empty() {
                    facts.push("On this computer".into());
                }
            }
            // A state newer than this app says nothing it could word.
            State::Unknown | State::Installing => facts.push("—".into()),
        }
    }
    if row.switched_off {
        facts.insert(0, "Switched off".to_owned());
    }
    let mut buttons = Vec::new();
    // A removal can still fail. Keep the listed controls' room until its
    // answer updates the row; the pane won't let them act in the meantime.
    if !runs {
        if row.can_install() {
            let label = if row.state == State::Failed {
                TRY_AGAIN_MORE
            } else if row.own_unused() {
                SET_UP_MORE
            } else {
                INSTALL_MORE
            };
            buttons.push((label.to_owned(), Opens::Install));
        }
        if removable(row) {
            buttons.push((REMOVE_MORE.to_owned(), Opens::Remove));
        }
    }
    Some(Row {
        harness: row.harness.clone(),
        name,
        facts: facts.join(" · "),
        warns,
        runs,
        buttons,
    })
}
