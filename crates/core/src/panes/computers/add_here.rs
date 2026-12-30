//! Putting this computer into the CortexKit account the app is in.
//!
//! Signing in on the Computers page puts the app into the account, as a
//! device of its own. The computer it runs on is another member, and until
//! it is in the account too, no phone and no other computer reaches the
//! Fonsos here. The installed `ck` adds it, in a run of its own that ends in
//! the person's browser. This module says when the page offers that, what
//! the card says at each point of the run, and what a press of it means. It
//! starts nothing.

use crate::account_login::{
    Event, JoinRequest, JoinState, Line as Said, Method, Refusal, Retry, Secret, Standing, Wait,
};
use crate::gate::Operation;

use super::desktop::{Joining, Way, grouped};
use super::remote::{Line, Tone};

mod waiting;
pub mod with_sign_in;
pub use waiting::WaitingWords;

/// Clears what a deleted account left on this computer.
pub const FORGET: &str = "ck account forget";
/// Connects another sign-in to an account that was made with an emailed code.
pub const LINK: &str = "ck account link --primary email --secondary github";
/// The line in place of "This app is in your account…" while the two are in
/// different ones.
pub const OTHER_ACCOUNT: &str = "This computer is in another CortexKit account than this app.";
/// The key of the button that starts, which the card gives the keyboard
/// right after the app's own sign-in.
pub const ADD_ID: &str = "here-add";
const STOPPED: &str = "Adding this computer stopped before it was done.";

impl Way {
    /// The ways a computer accepts, in the order the app's own sign-in shows
    /// them.
    const FOR_COMPUTERS: [Self; 5] = [
        Self::GitHub,
        Self::Google,
        Self::Apple,
        Self::Passkey,
        Self::Email,
    ];

    /// What the installed `ck` calls this way, if it accepts it for a computer.
    pub fn method(self, email_offered: bool) -> Option<Method> {
        match self {
            Self::GitHub => Some(Method::GitHub),
            Self::Google => Some(Method::Google),
            Self::Apple => Some(Method::Apple),
            Self::Passkey => Some(Method::Passkey),
            Self::Email => email_offered.then_some(Method::Email),
        }
    }
}

/// Whether the app itself is in an account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App<'a> {
    Out,
    /// In the account with this id, or in one whose id couldn't be read.
    In(Option<&'a str>),
    /// Neither yet: signing in, waiting for approval, or cleaning up.
    Between,
}

impl<'a> App<'a> {
    pub fn of(joining: Option<&Joining>, account: Option<&'a str>) -> Self {
        match joining {
            Some(Joining::NotJoined { .. }) => Self::Out,
            Some(Joining::Joined { .. }) => Self::In(account),
            _ => Self::Between,
        }
    }
}

/// How this computer stands to the app's account.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place<'a> {
    /// Not known, so nothing may be said of it.
    Unknown,
    /// Nothing to do: both are in the same account, or the app itself is in
    /// none and this computer didn't ask to join one.
    Fine,
    /// The app is in the account with this id and this computer in none.
    Missing(&'a str),
    /// The key is valid. Only an interactive sign-in can finish pairing.
    NeedsPairing,
    Joining(&'a JoinRequest),
    OtherAccount,
    /// The account this computer was in was deleted.
    AccountDeleted,
}

/// Compares the two. `here` is none while it isn't known, which never reads
/// as "in no account".
pub fn place<'a>(app: App<'a>, here: Option<&'a Standing>) -> Place<'a> {
    match (app, here) {
        (_, Some(Standing::AccountDeleted)) => Place::AccountDeleted,
        (_, None) | (App::In(None), _) => Place::Unknown,
        (App::In(Some(account)), Some(Standing::NotIn)) => Place::Missing(account),
        (App::In(Some(account)), Some(Standing::Removed(here))) if here == account => {
            Place::Missing(account)
        }
        (App::In(Some(account)), Some(Standing::NeedsPairing(here))) if here == account => {
            Place::NeedsPairing
        }
        (
            App::In(Some(_)),
            Some(Standing::Removed(_) | Standing::NeedsPairing(_) | Standing::DifferentAccounts),
        ) => Place::OtherAccount,
        (App::In(Some(account)), Some(Standing::Joining(request))) => {
            if request.account_id == account && request.state != JoinState::Cancelled {
                Place::Joining(request)
            } else {
                Place::Missing(account)
            }
        }
        // Whoever asked in a terminal has an app that is in no account, and
        // would ask a second time if nothing told of the first.
        (App::Out, Some(Standing::Joining(request))) if request.state != JoinState::Cancelled => {
            Place::Joining(request)
        }
        (App::In(Some(account)), Some(Standing::In(here))) if here != account => {
            Place::OtherAccount
        }
        _ => Place::Fine,
    }
}

impl Place<'_> {
    /// Whether adding this computer is still to do before a phone or another
    /// computer can reach it.
    pub fn to_do(self) -> bool {
        matches!(
            self,
            Self::Missing(_) | Self::Joining(_) | Self::NeedsPairing
        )
    }
}

/// Where one run of `ck account login` has got to.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Step {
    /// Started, with nothing to show yet.
    Asking,
    Browser {
        phrase: Secret,
    },
    Approval,
    Done,
    Cooldown {
        until: i64,
    },
    Refused(Refusal),
    /// The program ended without saying how.
    Stopped,
    /// The installed `ck` is too old to be asked this.
    Outdated,
}

/// What a line of the run asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Nothing,
    /// Open this page: the one the person's press asked for.
    Open(Secret),
    /// End the program: it named a page that isn't the account service's.
    End,
    /// End the resume and let a fresh status read decide what stands.
    ReadStatus {
        busy: bool,
    },
}

/// One run of `ck account login`, shown in every window alike.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    account: String,
    /// A resume needs no sign-in method and may open no browser page.
    way: Option<Way>,
    method: Option<Method>,
    step: Step,
    resumed: bool,
    heard: bool,
    page: Option<Secret>,
    /// The program wants a second sign-in: the account no longer takes this
    /// computer's old key, so it made a new one.
    once_more: bool,
    code: Option<Secret>,
    /// The page went to a browser. The account service lets a page be opened
    /// once, so the card then offers a new one instead of this one again.
    opened: bool,
    /// The page has to be opened by hand, so the card says where.
    by_hand: bool,
    /// The program got the app's own finished sign-in, so nobody pressed for
    /// a page of its own.
    with_sign_in: bool,
    retrying: Option<Retry>,
    vault_exhausted: bool,
}

impl Run {
    pub fn new(account: &str, way: Way) -> Self {
        Self::with_way(account, Some(way))
    }

    pub fn resume(account: &str) -> Self {
        Self::with_way(account, None)
    }

    fn with_way(account: &str, way: Option<Way>) -> Self {
        Self {
            account: account.into(),
            way,
            method: way.and_then(|way| way.method(true)),
            step: Step::Asking,
            resumed: false,
            heard: false,
            page: None,
            once_more: false,
            code: None,
            opened: false,
            by_hand: false,
            with_sign_in: false,
            retrying: None,
            vault_exhausted: false,
        }
    }

    /// The run that gets the app's own finished sign-in, which was by `way`.
    pub fn with_sign_in(account: &str, way: Way, email_offered: bool) -> Self {
        Self {
            with_sign_in: true,
            method: way.method(email_offered),
            ..Self::new(account, way)
        }
    }

    /// The browser method, including the fallback if the app supplied a sign-in.
    pub fn method(&self) -> Option<Method> {
        self.method
    }

    /// Whether the run added this computer with the app's own sign-in. The
    /// page then shows the joined account and no card about the computer.
    pub fn done_with_sign_in(&self) -> bool {
        self.with_sign_in && self.done()
    }

    pub fn wait_to_retry(&mut self, reason: Retry) {
        self.step = Step::Asking;
        self.retrying = Some(reason);
    }

    pub fn failed_with_sign_in(&self) -> bool {
        self.with_sign_in
            && matches!(
                self.step,
                Step::Refused(_) | Step::Stopped | Step::Cooldown { .. }
            )
    }

    pub fn vault_exhausted(&mut self) {
        self.vault_exhausted = true;
    }

    /// The account the run adds this computer to.
    pub fn account(&self) -> &str {
        &self.account
    }

    pub fn is_resume(&self) -> bool {
        self.way.is_none()
    }

    /// Whether the program still works or waits.
    pub fn running(&self) -> bool {
        matches!(
            self.step,
            Step::Asking | Step::Browser { .. } | Step::Approval
        )
    }

    pub fn done(&self) -> bool {
        self.step == Step::Done
    }

    /// The page the run waits for the person on.
    pub fn page(&self) -> Option<&Secret> {
        self.page
            .as_ref()
            .filter(|_| matches!(self.step, Step::Browser { .. }))
    }

    /// The person took the link to open it themselves.
    pub fn opens_by_hand(&mut self) {
        self.by_hand = true;
    }

    /// The browser didn't open, so the page can still be opened.
    pub fn not_opened(&mut self) {
        self.by_hand = true;
        self.opened = false;
    }

    /// The person's press sent the page to a browser.
    pub fn page_opened(&mut self) {
        self.opened = true;
    }

    /// The way and the account to start over with, while the page waits for
    /// the person.
    pub fn over_again(&self) -> Option<(Way, Method, &str)> {
        self.page()?;
        let way = self.way?;
        Some((way, self.method?, &self.account))
    }

    /// Takes one line of the program. Only the first link of a run is to be
    /// opened, because the person pressed once. For a second one, and for any
    /// in a run that got the app's own sign-in, the card says why it is there
    /// and has a button.
    pub fn hear(&mut self, said: Said, now_ms: i64) -> Next {
        let Said::Event(event) = said else {
            return Next::Nothing;
        };
        self.heard = true;
        if !self.running() {
            return Next::Nothing;
        }
        match event {
            Event::Resumed => self.resumed = true,
            Event::Link { .. } if self.is_resume() => return Next::ReadStatus { busy: false },
            Event::Link { url, phrase } => {
                if crate::account_login::account_page(&url).is_none() {
                    self.step = Step::Refused(Refusal {
                        code: "unexpected_link".into(),
                        message: "The sign-in page wasn\u{2019}t one of your account\u{2019}s, \
                                  so it wasn\u{2019}t opened."
                            .into(),
                        retry_after: false,
                        cooldown_s: None,
                    });
                    return Next::End;
                }
                self.step = Step::Browser { phrase };
                match self.page.replace(url.clone()) {
                    None if self.with_sign_in => {}
                    None => {
                        self.opened = true;
                        return Next::Open(url);
                    }
                    Some(before) if before != url => {
                        self.once_more = true;
                        self.opened = false;
                    }
                    Some(_) => {}
                }
            }
            Event::Code(code) => {
                self.code = Some(code);
                self.step = Step::Approval;
            }
            Event::Waiting(Wait::Approval) => self.step = Step::Approval,
            Event::Waiting(Wait::SignIn) => {}
            Event::Done { .. } => self.step = Step::Done,
            Event::Refused(refusal)
                if let Some(seconds) = refusal.cooldown_s
                    && let Ok(ms) = i64::try_from(seconds.saturating_mul(1_000))
                    && let Some(until) = now_ms.checked_add(ms) =>
            {
                self.step = Step::Cooldown { until };
            }
            Event::Refused(refusal) if self.is_resume() => match refusal.code.as_str() {
                "enrollment_cancelled" | "nothing_to_resume" => {
                    return Next::ReadStatus { busy: false };
                }
                "enrollment_busy" => return Next::ReadStatus { busy: true },
                _ => self.step = Step::Refused(refusal),
            },
            Event::Refused(refusal) => self.step = Step::Refused(refusal),
        }
        Next::Nothing
    }

    /// The program ended, with its exit code, or could not be started.
    /// What it said before it ended stands.
    pub fn ended(&mut self, exit: Option<i32>) {
        if self.running() {
            self.step = if !self.is_resume()
                && exit == Some(crate::account_login::UNKNOWN_ARGUMENTS)
                && !self.heard
            {
                Step::Outdated
            } else {
                Step::Stopped
            };
        }
    }

    /// What Copy details puts on the clipboard.
    pub fn details(&self) -> Option<String> {
        match &self.step {
            Step::Refused(refusal) => Some(format!("{}: {}", refusal.code, refusal.message)),
            _ => None,
        }
    }
}

/// What helps after a refusal, by its code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Help {
    OtherAccount,
    /// Trying again goes on with the same request, or makes a new one after
    /// somebody called the last one off.
    Again,
    Declined,
    Busy,
    Ways,
    /// A code the app knows nothing to do about, so its details can be sent
    /// to somebody who does.
    Details,
}

fn help(code: &str) -> Help {
    match code {
        "account_mismatch" | "needs_account" | "unproven_account" => Help::OtherAccount,
        "sign_in_timeout"
        | "transport_error"
        | "service_refused"
        | "connected_devices_unavailable"
        | "enrollment_cancelled"
        | "pair_reply_lost"
        | "pair_reply_unconfirmed" => Help::Again,
        "join_declined" => Help::Declined,
        "enrollment_busy" => Help::Busy,
        "unsupported_method" => Help::Ways,
        _ => Help::Details,
    }
}

/// A press on the card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    /// Add this computer, or try again: starts the program, or first asks
    /// for the way to sign in when the app doesn't know it.
    Add,
    Way(Way),
    NotNow,
    Unfold,
    OpenPage,
    /// Ends the run and starts it anew, with a new page: the one that waits
    /// can't be opened twice.
    StartOver,
    CopyLink,
    Cancel,
    CopyDetails,
    /// Copies a command the card names.
    CopyCommand(&'static str),
    Updates,
}

impl Act {
    /// The key that presses it. Every button has one, because Tab stays on
    /// the pane and never goes to a button in it. The card's main button
    /// takes `i`, and no state shows two kinds of Copy.
    pub fn key(self) -> Option<&'static str> {
        match self {
            Self::Add | Self::Unfold | Self::Updates => Some("i"),
            Self::NotNow => Some("n"),
            // Only one of them stands at a time.
            Self::OpenPage | Self::StartOver => Some("b"),
            Self::CopyLink | Self::CopyDetails | Self::CopyCommand(_) => Some("l"),
            Self::Cancel => Some("Esc"),
            Self::Way(way) => ["1", "2", "3", "4", "5"]
                .into_iter()
                .zip(Way::FOR_COMPUTERS)
                .find_map(|(key, each)| (each == way).then_some(key)),
        }
    }

    /// The key as the pane's key handler names it.
    fn answers(self, name: &str) -> bool {
        self.key()
            .is_some_and(|key| key == name || (key == "Esc" && name == "escape"))
    }
}

/// The one operation a press that starts the program authorises: this
/// computer into the account with this id, by this way of signing in.
pub fn add(account: &str, method: Method) -> Operation {
    add_operation(account, method.argument())
}

pub fn retry_signed_in(account: &str) -> Operation {
    add_operation(account, "signed-in")
}

pub fn show_code(account: &str) -> Operation {
    add_operation(account, "resume")
}

fn add_operation(account: &str, choice: &str) -> Operation {
    Operation {
        kind: "account.add_computer",
        target: account.into(),
        choice: choice.into(),
    }
}

/// Opening the page or copying its address. The operation names the
/// account, never the address, which would let its reader finish the
/// sign-in.
pub fn page_operation(act: Act, account: &str) -> Option<Operation> {
    let kind = match act {
        Act::OpenPage => "account.open_add_page",
        Act::CopyLink => "account.copy_add_link",
        _ => return None,
    };
    Some(Operation {
        kind,
        target: account.into(),
        choice: kind.into(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: &'static str,
    pub label: &'static str,
    pub strong: bool,
    pub act: Act,
    pub enabled: bool,
}

const fn button(id: &'static str, label: &'static str, strong: bool, act: Act) -> Button {
    Button {
        id,
        label,
        strong,
        act,
        enabled: true,
    }
}

const CANCEL: Button = button("here-cancel", "Cancel", false, Act::Cancel);
const NOT_NOW: Button = button("here-not-now", "Not now", false, Act::NotNow);
const AGAIN: Button = button("here-again", "Try again", true, Act::Add);
const COPY_DETAILS: Button = button("here-copy-details", "Copy details", false, Act::CopyDetails);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Line(Line),
    /// The words the browser's page must show, or the code to type on the
    /// device that approves, drawn large.
    Large(String),
    /// A command to run in a terminal on this computer, with the button that
    /// copies it.
    Command(&'static str, Button),
    Buttons(Vec<Button>),
}

fn line(words: impl Into<String>, tone: Tone) -> Part {
    Part::Line(Line {
        words: words.into(),
        tone,
    })
}

/// What stands first in the account area.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shown {
    /// The card folded by Not now: its words and the button that unfolds it.
    Folded(&'static str, Button),
    Card {
        title: String,
        parts: Vec<Part>,
    },
}

impl Shown {
    fn buttons(&self) -> impl Iterator<Item = &Button> {
        let (folded, parts) = match self {
            Self::Folded(_, button) => (Some(button), &[][..]),
            Self::Card { parts, .. } => (None, &parts[..]),
        };
        folded
            .into_iter()
            .chain(parts.iter().flat_map(|part| match part {
                Part::Buttons(buttons) => &buttons[..],
                Part::Command(_, copy) => std::slice::from_ref(copy),
                _ => &[],
            }))
    }

    /// Whether the card offers `act` now.
    pub fn offers(&self, act: Act) -> bool {
        self.buttons()
            .any(|button| button.enabled && button.act == act)
    }

    /// A pointer press must still refer to the button that was drawn.
    pub fn offers_button(&self, act: Act, id: &str) -> bool {
        self.buttons()
            .any(|button| button.enabled && button.act == act && button.id == id)
    }

    /// The press the pane key `name` stands for.
    pub fn key(&self, name: &str) -> Option<Act> {
        self.buttons()
            .filter(|button| button.enabled)
            .map(|button| button.act)
            .find(|act| act.answers(name))
    }
}

/// The facts the card is made from.
pub struct Facts<'a> {
    pub place: Place<'a>,
    pub run: Option<&'a Run>,
    /// The app's own card says that this computer is being added, because the
    /// app's request to join waits for it.
    pub app_waits: bool,
    /// This computer's name, when Connected Devices has one.
    pub name: Option<&'a str>,
    /// How the app's own sign-in was done, when that was in this run of the
    /// app.
    pub signed_in_by: Option<Way>,
    /// Whether this visit's sign-in choices include an emailed code.
    pub email_offered: bool,
    /// The person pressed Add and is asked for the way.
    pub choosing: bool,
    /// The person pressed Not now.
    pub folded: bool,
    pub waiting: WaitingWords,
}

/// The ways to sign in, and `last` after them.
fn ways(email_offered: bool, last: Option<Button>) -> Part {
    Part::Buttons(
        Way::FOR_COMPUTERS
            .into_iter()
            .filter(|way| way.method(email_offered).is_some())
            .map(|way| button("here-way", way.name(), false, Act::Way(way)))
            .chain(last)
            .collect(),
    )
}

/// The card, or none where there is nothing to say. A run that goes on or is
/// done shows whatever else was read meanwhile; one that failed goes once
/// this computer is known to be in the account after all.
pub fn shown(facts: &Facts<'_>) -> Option<Shown> {
    if facts.app_waits {
        return None;
    }
    if let Some(run) = facts.run
        && !run.done_with_sign_in()
        && (run.running()
            || (run.done()
                && !matches!(
                    facts.place,
                    Place::NeedsPairing | Place::OtherAccount | Place::AccountDeleted
                ))
            || if run.is_resume() {
                matches!(facts.place, Place::Joining(request) if request.state == JoinState::Waiting)
            } else {
                matches!(facts.place, Place::Missing(_) | Place::Unknown)
            })
    {
        return Some(run_card(run, facts));
    }
    match facts.place {
        Place::Unknown | Place::Fine | Place::OtherAccount => None,
        Place::Joining(request) => Some(waiting::card(request, facts.waiting)),
        Place::NeedsPairing => Some(Shown::Card {
            title: "Finish connecting this computer in Terminal".into(),
            parts: vec![command("here-copy-pair", super::LOGIN_COMMAND)],
        }),
        Place::AccountDeleted => Some(Shown::Card {
            title: "The account of this computer was deleted.".into(),
            parts: vec![
                line(
                    "Run this in a terminal here. Then add this computer again.",
                    Tone::Soft,
                ),
                command("here-copy-forget", FORGET),
            ],
        }),
        Place::Missing(_) if facts.folded => Some(Shown::Folded(
            "This computer isn\u{2019}t in your account.",
            button("here-unfold", "Add it\u{2026}", false, Act::Unfold),
        )),
        Place::Missing(_) if facts.signed_in_by == Some(Way::Email) && !facts.email_offered => {
            Some(Shown::Card {
                title: add_title(facts.name),
                parts: facts
                    .waiting
                    .called_off()
                    .into_iter()
                    .chain(emailed_code())
                    .collect(),
            })
        }
        Place::Missing(_) => Some(Shown::Card {
            title: add_title(facts.name),
            parts: facts
                .waiting
                .called_off()
                .into_iter()
                .chain([line(
                    "Alfonso is signed in. This computer isn\u{2019}t yet, so your phone and your \
                 other computers can\u{2019}t reach the Fonsos here. Confirm once more in your \
                 browser.",
                    Tone::Soft,
                )])
                .chain(if facts.choosing {
                    vec![ways(facts.email_offered, Some(CANCEL))]
                } else {
                    vec![Part::Buttons(vec![
                        button(ADD_ID, "Add this computer\u{2026}", true, Act::Add),
                        NOT_NOW,
                    ])]
                })
                .collect(),
        }),
    }
}

fn add_title(name: Option<&str>) -> String {
    format!("Add {} to your account", name.unwrap_or("this computer"))
}

/// Why an emailed code isn't enough, and the ways there. The account may have
/// another way to sign in already, which nothing tells the app.
fn emailed_code() -> Vec<Part> {
    vec![
        line(
            "Alfonso is signed in. This computer isn’t yet, so your phone and your \
             other computers can’t reach the Fonsos here.",
            Tone::Soft,
        ),
        line(
            "Sign in once more for this computer, with a way that belongs to the same account:",
            Tone::Soft,
        ),
        ways(false, Some(NOT_NOW)),
        line(
            "Only ever used emailed codes? Connect GitHub to your account first. Run this in a terminal here:",
            Tone::Quiet,
        ),
        command("here-copy-link-command", LINK),
        line(
            "If your account has a computer already, this takes 48 hours, because CortexKit \
             warns your devices first.",
            Tone::Quiet,
        ),
    ]
}

/// A command to run in a terminal, and the button that copies it.
fn command(id: &'static str, command: &'static str) -> Part {
    Part::Command(
        command,
        button(id, "Copy", false, Act::CopyCommand(command)),
    )
}

const ONCE_MORE: &str = "This computer gets a new key, so please sign in once more.";
const NOT_THE_FIRST: &str = "Your account has had a computer before, so this one needs a \
                             confirmation in the browser.";

/// Around the words to compare with those on a page of the account service.
pub(super) const PAGE_SHOWS: &str = "The page must show these words:";
pub(super) const SHOWS_OTHERS: &str = "If it shows others, close it and press Cancel.";

fn run_card(run: &Run, facts: &Facts<'_>) -> Shown {
    let card = |title: &str, parts: Vec<Part>| Shown::Card {
        title: title.into(),
        parts,
    };
    let resumed = run
        .resumed
        .then(|| line("Going on with the request from before.", Tone::Quiet));
    let try_again = || {
        if facts.choosing {
            ways(facts.email_offered, Some(CANCEL))
        } else {
            Part::Buttons(vec![AGAIN])
        }
    };
    match &run.step {
        Step::Asking => card(
            // With the app's own sign-in there is no page to confirm on yet,
            // and mostly there will be none.
            if run.is_resume() {
                "Waiting for approval"
            } else if run.with_sign_in {
                "Adding this computer\u{2026}"
            } else {
                "Confirm in your browser"
            },
            resumed
                .into_iter()
                .chain([
                    line(
                        match run.retrying {
                            Some(Retry::Devices | Retry::Vault) => {
                                "Waiting for Connected Devices to start…"
                            }
                            Some(Retry::Connection) => "The connection was lost. Trying again…",
                            None => "Asking the account service…",
                        },
                        Tone::Quiet,
                    ),
                    Part::Buttons(vec![CANCEL]),
                ])
                .collect(),
        ),
        Step::Browser { phrase } => card(
            "Confirm in your browser",
            resumed
                .into_iter()
                .chain(if run.once_more {
                    Some(line(ONCE_MORE, Tone::Main))
                } else {
                    run.with_sign_in.then(|| line(NOT_THE_FIRST, Tone::Main))
                })
                .chain([
                    line(PAGE_SHOWS, Tone::Main),
                    Part::Large(phrase.expose().to_owned()),
                    line(SHOWS_OTHERS, Tone::Soft),
                    Part::Buttons(vec![
                        if run.opened {
                            button("here-start-over", "Start over", false, Act::StartOver)
                        } else {
                            button("here-open", "Open the page", true, Act::OpenPage)
                        },
                        button("here-copy-link", "Copy link", false, Act::CopyLink),
                        CANCEL,
                    ]),
                ])
                .chain([line(
                    if run.by_hand {
                        "Open the link on this computer. It works once."
                    } else {
                        "The link works once."
                    },
                    Tone::Quiet,
                )])
                .chain((run.method == Some(Method::Email)).then(waiting::email))
                .collect(),
        ),
        Step::Approval => {
            let approve = facts.waiting.approve();
            let words = if run.code.is_some() {
                format!("{approve}, and type this code there:")
            } else {
                format!("{approve}.")
            };
            card(
                "Waiting for approval",
                resumed
                    .into_iter()
                    .chain([line(words, Tone::Main)])
                    .chain(
                        run.code
                            .as_ref()
                            .map(|code| Part::Large(grouped(code.expose()))),
                    )
                    .chain([waiting::before_cancel(facts.place, facts.waiting)])
                    .chain(waiting::reason(facts.place))
                    .chain([Part::Buttons(vec![CANCEL])])
                    .collect(),
            )
        }
        Step::Done => card(
            &format!(
                "{} is in your account.",
                facts.name.unwrap_or("This computer")
            ),
            Vec::new(),
        ),
        Step::Stopped => card(STOPPED, vec![try_again()]),
        Step::Outdated => card(
            "Update CortexKit first, then add this computer.",
            vec![Part::Buttons(vec![button(
                "here-updates",
                "Open Updates",
                true,
                Act::Updates,
            )])],
        ),
        Step::Cooldown { until } => card(
            &super::desktop::ask_again_at("This computer", *until, facts.waiting.zone),
            (facts.waiting.now_ms >= *until)
                .then(|| Part::Buttons(vec![AGAIN]))
                .into_iter()
                .collect(),
        ),
        Step::Refused(refusal) if run.with_sign_in && refusal.retry().is_some() => {
            let words = match refusal.code.as_str() {
                "vault_error" if run.vault_exhausted => "The Credential Vault didn’t answer.",
                "connected_devices_unavailable" | "vault_error" => {
                    "Connected Devices didn’t start within a minute."
                }
                "enrollment_busy" => "Another try to add this computer is still running.",
                _ => {
                    "The connection was lost. Your account may have the request already; trying again doesn’t make a second one."
                }
            };
            card(
                &format!(
                    "{} couldn’t be added yet",
                    facts.name.unwrap_or("This computer")
                ),
                vec![line(words, Tone::Soft), try_again()],
            )
        }
        Step::Refused(refusal) if run.with_sign_in => {
            let help = help(&refusal.code);
            let explanation = match help {
                Help::OtherAccount if run.page.is_some() => {
                    Some("You confirmed with another account than the one Alfonso uses.")
                }
                Help::Declined => Some("It was declined on another device."),
                Help::Busy => Some("Another program is adding this computer already."),
                _ => None,
            };
            let copy_details = (help == Help::Details).then_some(COPY_DETAILS);
            let buttons = if facts.choosing {
                vec![ways(facts.email_offered, Some(CANCEL))]
            } else {
                vec![Part::Buttons(
                    [AGAIN].into_iter().chain(copy_details).collect(),
                )]
            };
            card(
                &refusal.message,
                explanation
                    .into_iter()
                    .map(|words| line(words, Tone::Soft))
                    .chain(buttons)
                    .collect(),
            )
        }
        Step::Refused(refusal) => {
            let again = |words: &str| vec![line(words, Tone::Soft), Part::Buttons(vec![AGAIN])];
            card(
                &refusal.message,
                match help(&refusal.code) {
                    Help::OtherAccount => {
                        again("You confirmed with another account than the one Alfonso uses.")
                    }
                    Help::Declined => again("It was declined on another device."),
                    Help::Busy => again("Another program is adding this computer already."),
                    Help::Again => vec![try_again()],
                    Help::Ways if !run.is_resume() => vec![ways(facts.email_offered, None)],
                    Help::Ways => vec![Part::Buttons(vec![AGAIN, COPY_DETAILS])],
                    Help::Details => vec![Part::Buttons(vec![AGAIN, COPY_DETAILS])],
                },
            )
        }
    }
}

/// The way a press of [`Act::Add`] signs in with: the one the ended run
/// used, else the one the app's own sign-in used. None when the person has
/// to be asked.
pub fn known_way(
    run: Option<&Run>,
    signed_in_by: Option<Way>,
    email_offered: bool,
) -> Option<(Way, Method)> {
    let way = match run {
        Some(run) if run.with_sign_in || refused_the_way(run) => None,
        Some(run) => run.way,
        None => signed_in_by,
    }?;
    way.method(email_offered).map(|method| (way, method))
}

fn refused_the_way(run: &Run) -> bool {
    matches!(&run.step, Step::Refused(refusal) if help(&refusal.code) == Help::Ways)
}

#[cfg(test)]
mod tests;
