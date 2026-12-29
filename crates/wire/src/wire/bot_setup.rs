//! The JSON lines that `ck auth github-app create --json` writes on standard
//! output, and what a whole run of that command came to. `ck` is the
//! command-line program of Credential Vault (the vault), which drives GitHub
//! App creation and installation for a bot on this computer.
//!
//! Everything here is pure: no process is started, no page is visited, no file
//! is written and no module is called. An `open` line is decoded into
//! [`OpenPage`] data; showing or opening that page is the caller's own later,
//! person-authorized act. Page rules (which words a refusal reads in, which
//! buttons a page offers) belong outside this module too: `code` and
//! `notice_issue` are kept as strings so later versions' codes still arrive.
//!
//! Secrecy and truth rules:
//! - A create address (`http://127.0.0.1:<port>/start`) names a one-run listener
//!   on this computer, so it is held as [`CreateUrl`]: `Debug` hides it and
//!   dropping it wipes it. [`Line::Unreadable`], [`UnknownReason`] and [`Outcome`]
//!   carry no create address at all.
//! - Only an `open` `create` with `sensitive: true` and that exact loopback
//!   `/start` address on a nonzero port is accepted, and an `open` `install`
//!   only in the exact form `https://github.com/apps/<slug>/installations/new`.
//! - `installed` and `done` give no permission to write in a repository.
//! - Without a clean terminal line (`done` with exit code 0, or `refused` with
//!   a nonzero exit code, last on standard output and consistent with what came
//!   before it), the outcome is [`Outcome::Unknown`]. Once any line is
//!   unreadable, unknown or inconsistent, [`RunReader::push`] hands the caller
//!   no later line as an event. Nothing here ever retries on its own: whether
//!   and how to go on is for the person on the page.

use std::fmt;

use serde::Deserialize;
use serde_json::Value;

use crate::account_login::{Secret, name_for_log};

const CREATE_PREFIX: &str = "http://127.0.0.1:";
const CREATE_PATH: &str = "/start";
const GITHUB_ORIGIN: &str = "https://github.com";
const GITHUB_HOST: &str = "github.com";
const INSTALL_PREFIX: &str = "https://github.com/apps/";
const INSTALL_SUFFIX: &str = "/installations/new";

/// A checked create address (`http://127.0.0.1:<nonzero port>/start`).
/// Wiped when dropped, and hidden in `Debug`. Never write [`Self::expose`]'s
/// return value to a log, an error or a file.
#[derive(Clone, PartialEq, Eq)]
pub struct CreateUrl(Secret);

impl CreateUrl {
    /// The address itself, to hand to a browser and nowhere else.
    pub fn expose(&self) -> &str {
        self.0.expose()
    }
}

impl fmt::Debug for CreateUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CreateUrl(<hidden>)")
    }
}

/// What a create page's `replaces` field says this bot takes the place of.
/// It appears only when a new bot replaces an earlier one; the reader never
/// turns an unexpected value (such as `false` or `""`) into "no replacement".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// The earlier bot's slug.
    Slug(String),
    /// JSON `true`: it replaces an earlier bot that has no valid slug.
    Unnamed,
}

/// A page the helper asks to have opened, as data already checked on arrival.
/// Never opened by this module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OpenPage {
    /// Create the bot at GitHub on the helper's local page. Accepted only with
    /// `sensitive: true` and a [`CreateUrl`].
    Create {
        url: CreateUrl,
        replaces: Option<Replacement>,
    },
    /// Install an already saved bot at GitHub, in the exact form
    /// `https://github.com/apps/<slug>/installations/new`.
    Install { url: String },
}

impl OpenPage {
    /// The address to hand to a browser. For `create`, treat it as secret and
    /// never log or display it.
    pub fn url(&self) -> &str {
        match self {
            Self::Create { url, .. } => url.expose(),
            Self::Install { url } => url,
        }
    }

    /// The earlier bot this creation replaces, if the line said so. Always
    /// `None` for an install page.
    pub fn replaces(&self) -> Option<&Replacement> {
        match self {
            Self::Create { replaces, .. } => replaces.as_ref(),
            Self::Install { .. } => None,
        }
    }

    /// The bot slug an install page targets. `None` for a create page: a new
    /// bot's slug is only known once `created` reports it.
    pub fn slug(&self) -> Option<&str> {
        match self {
            Self::Create { .. } => None,
            Self::Install { url } => install_slug(url),
        }
    }
}

/// A `done` line. It says nothing about permission to write in a repository.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Done {
    /// The bot's slug, which alone identifies it.
    pub slug: String,
    /// The `notices` field (`true`, `false`, or `None` for `null`). It is
    /// `None` when the command went on with a saved App, because the vault
    /// doesn't say whether that App's destination is registered.
    pub notices: Option<bool>,
    /// An optional issue code beside `notices` (for example `"no_relay"`),
    /// kept as written for page rules to word.
    pub notice_issue: Option<String>,
}

/// A `refused` line. Page rules choose their own words by `code` and by
/// [`BotState`], expecting later versions to add codes; `message` is the
/// sentence the command printed, kept as data and never matched on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
    /// `slug` as the line carried it, if any. What it means depends on `code`
    /// and the earlier lines: [`bot_state`] applies the producer's order.
    pub slug: Option<String>,
}

/// One decoded event of `ck auth github-app create --json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Open(OpenPage),
    /// GitHub made the App. Only `slug` identifies it; `name` is the name
    /// GitHub's form suggested, which the person can change there.
    Created {
        slug: String,
        name: String,
    },
    /// The helper confirmed the App is installed. This gives no permission to
    /// write in a repository.
    Installed {
        slug: String,
    },
    Done(Done),
    Refused(Refusal),
}

impl Event {
    /// The event's name, which holds no address and is the only part of an
    /// `open` event meant for a log line.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Open(_) => "open",
            Self::Created { .. } => "created",
            Self::Installed { .. } => "installed",
            Self::Done(_) => "done",
            Self::Refused(_) => "refused",
        }
    }
}

/// What one line of output came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Event(Event),
    /// An `event` name this app doesn't know, cleaned to plain characters.
    /// Kept by name so a log can name it; a run reader treats it as making
    /// the run's outcome unknown.
    Unknown(String),
    /// Not JSON, not an event, missing a required field, or an `open` whose
    /// address, `sensitive` flag or `replaces` isn't accepted. Nothing of the
    /// line is kept, because it may hold a create address.
    Unreadable,
}

/// Where the bot stands after a `refused` line, applying the rules in
/// `fixtures/github-bot-create-json-v1/README.md` in order (the first
/// matching rule counts, as spelled out on the variants below).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BotState {
    /// `code` was `github_app_unsaved`: the App exists at GitHub, but not in
    /// the vault. `slug` names it if GitHub said it. Checked before `slug` on
    /// the line, because `github_app_unsaved` can carry a `slug` too.
    UnsavedAtGithub { slug: Option<String> },
    /// `code` was `not_found`: the App was removed from the vault during the
    /// run. Checked before `slug` on the line.
    RemovedFromVault,
    /// A `slug` on the `refused` line, with `code` neither `github_app_unsaved`
    /// nor `not_found`: the App is saved in the vault. The same command goes
    /// on with it and makes no second one — but starting that continuation is
    /// never automatic.
    Saved { slug: String },
    /// An `open` for `create` came before `refused`: the App may exist at
    /// GitHub. Check there and in the vault before anything else.
    MayExistAtGithub,
    /// None of the rows above fit: this run didn't open GitHub to create a
    /// bot. An App from an earlier run may still exist.
    NotOpenedToCreate,
}

/// What the lines before a run's terminal line showed, counting only lines
/// that fit where they stood.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Progress {
    pub opened_create: bool,
    pub created: bool,
    pub opened_install: bool,
    pub installed: bool,
}

/// A clean `done` terminal (`done` was last and exit code was 0).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoneOutcome {
    pub done: Done,
    pub progress: Progress,
}

impl DoneOutcome {
    /// Whether the command went on with an App already in the vault rather
    /// than creating one in this run (neither [`Done::notices`] nor
    /// [`Progress`] says anything about repository write access).
    pub fn went_on_with_saved_app(&self) -> bool {
        !self.progress.created
    }
}

/// A clean `refused` terminal (`refused` was last and exit code was nonzero).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedOutcome {
    pub refusal: Refusal,
    pub bot: BotState,
    pub progress: Progress,
}

/// Why a run's outcome isn't known. Carries no text from the program, so none
/// of these can ever print a create address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnknownReason {
    /// Output ended without `done` or `refused` (or had only lines that
    /// couldn't be read).
    MissingTerminal,
    /// Another line came after `done` or `refused`.
    AfterTerminal,
    /// `done` without exit code 0, or `refused` without a nonzero exit code.
    /// Also when the process has no exit code (for example it ended by signal).
    ExitCodeMismatch,
    /// A line wasn't readable as a complete, accepted event.
    UnreadableLine,
    /// A line named an `event` this version doesn't know, so the sequence
    /// can't be vouched for.
    UnknownEvent,
    /// Events came in an order the flow doesn't have (such as `done` without
    /// `installed`, `created` without an `open` for `create`, or an install
    /// open or `installed` after an `open` for `create` but before `created`).
    OutOfOrder,
    /// The slugs in `created`, the install address, `installed`, `done` or
    /// `refused` disagreed with one another.
    SlugMismatch,
}

/// What a whole run of `ck auth github-app create --json` came to. Neither
/// `Unknown` nor any `Refused` state is an instruction to run the command
/// again: a person decides the next step.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(DoneOutcome),
    Refused(RefusedOutcome),
    Unknown(UnknownReason),
}

/// Every field any line has. None is required in the struct itself, because
/// which ones are depends on `event`; `replaces` keeps its raw JSON value so
/// an unexpected value is never mistaken for an absent one.
#[derive(Deserialize)]
struct Raw {
    event: String,
    step: Option<String>,
    url: Option<Secret>,
    sensitive: Option<bool>,
    #[serde(default)]
    replaces: serde_json::Value,
    slug: Option<String>,
    name: Option<String>,
    notices: Option<bool>,
    notice_issue: Option<String>,
    code: Option<String>,
    message: Option<String>,
}

/// Reads one line of standard output (with or without its line ending).
pub fn line(bytes: &[u8]) -> Line {
    let Ok(raw) = serde_json::from_slice::<Raw>(bytes) else {
        return Line::Unreadable;
    };
    if !matches!(
        raw.event.as_str(),
        "open" | "created" | "installed" | "done" | "refused"
    ) {
        return Line::Unknown(name_for_log(&raw.event));
    }
    event(raw).map_or(Line::Unreadable, Line::Event)
}

fn event(raw: Raw) -> Option<Event> {
    match raw.event.as_str() {
        "open" => {
            let url = raw.url?;
            match raw.step.as_deref()? {
                "create" => {
                    if raw.sensitive != Some(true) || !is_create_url(url.expose()) {
                        return None;
                    }
                    let replaces = replacement(raw.replaces)?;
                    Some(Event::Open(OpenPage::Create {
                        url: CreateUrl(url),
                        replaces,
                    }))
                }
                "install" => {
                    install_slug(url.expose())?;
                    Some(Event::Open(OpenPage::Install {
                        url: url.expose().to_owned(),
                    }))
                }
                _ => None,
            }
        }
        "created" => {
            let slug = raw.slug?;
            if !valid_slug(&slug) {
                return None;
            }
            Some(Event::Created {
                slug,
                name: raw.name?,
            })
        }
        "installed" => {
            let slug = raw.slug?;
            if !valid_slug(&slug) {
                return None;
            }
            Some(Event::Installed { slug })
        }
        "done" => {
            let slug = raw.slug?;
            if !valid_slug(&slug) {
                return None;
            }
            Some(Event::Done(Done {
                slug,
                notices: raw.notices,
                notice_issue: raw.notice_issue,
            }))
        }
        "refused" => {
            let code = raw.code.filter(|code| !code.is_empty())?;
            if raw.slug.as_deref().is_some_and(str::is_empty) {
                return None;
            }
            Some(Event::Refused(Refusal {
                code,
                message: raw.message?,
                slug: raw.slug,
            }))
        }
        _ => None,
    }
}

fn replacement(value: Value) -> Option<Option<Replacement>> {
    match value {
        Value::Null => Some(None),
        Value::Bool(true) => Some(Some(Replacement::Unnamed)),
        Value::String(slug) if valid_slug(&slug) => Some(Some(Replacement::Slug(slug))),
        _ => None,
    }
}

/// Whether `address` is exactly `http://127.0.0.1:<nonzero port>/start`.
/// Only this loopback host, scheme and path are accepted; no user, query,
/// fragment or extra slash, and no `0` or out-of-range port. `Url` reports no
/// port for HTTP's default port `80`, so an explicit `:80` is refused too,
/// which is fine for a listener on an ephemeral port.
pub fn is_create_url(address: &str) -> bool {
    let port_text = address
        .strip_prefix(CREATE_PREFIX)
        .and_then(|rest| rest.strip_suffix(CREATE_PATH));
    let Some(port_text) = port_text else {
        return false;
    };
    if port_text.is_empty()
        || port_text.len() > 5
        || port_text.starts_with('0')
        || !port_text.bytes().all(|b| b.is_ascii_digit())
    {
        return false;
    }
    let Ok(port) = port_text.parse::<u16>() else {
        return false;
    };
    if port == 0 {
        return false;
    }
    let Ok(parsed) = url::Url::parse(address) else {
        return false;
    };
    parsed.scheme() == "http"
        && parsed.host_str() == Some("127.0.0.1")
        && parsed.port() == Some(port)
        && parsed.path() == CREATE_PATH
        && parsed.query().is_none()
        && parsed.fragment().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

/// The `<slug>` in an exact `https://github.com/apps/<slug>/installations/new`
/// address, or `None` for anything else (another host or scheme, a port, user
/// info, a query, a fragment, an extra or encoded path segment).
pub fn install_slug(address: &str) -> Option<&str> {
    let slug = address
        .strip_prefix(INSTALL_PREFIX)
        .and_then(|rest| rest.strip_suffix(INSTALL_SUFFIX))?;
    if !valid_slug(slug) {
        return None;
    }
    let parsed = url::Url::parse(address).ok()?;
    let path = address.strip_prefix(GITHUB_ORIGIN)?;
    (parsed.scheme() == "https"
        && parsed.host_str() == Some(GITHUB_HOST)
        && parsed.port().is_none()
        && parsed.username().is_empty()
        && parsed.password().is_none()
        && parsed.query().is_none()
        && parsed.fragment().is_none()
        && parsed.path() == path)
        .then_some(slug)
}

pub(super) fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Applies the rules in `fixtures/github-bot-create-json-v1/README.md`
/// for what a `refused` line means for the bot: `github_app_unsaved` first,
/// then `not_found`, then a `slug` on the line, then an earlier `open` for
/// `create`, and otherwise no GitHub page opened to create a bot.
pub fn bot_state(refusal: &Refusal, progress: Progress) -> BotState {
    if refusal.code == "github_app_unsaved" {
        return BotState::UnsavedAtGithub {
            slug: refusal.slug.clone(),
        };
    }
    if refusal.code == "not_found" {
        return BotState::RemovedFromVault;
    }
    if let Some(slug) = &refusal.slug {
        return BotState::Saved { slug: slug.clone() };
    }
    if progress.opened_create {
        return BotState::MayExistAtGithub;
    }
    BotState::NotOpenedToCreate
}

/// Reads a run's standard output line by line as it arrives, so a caller can
/// handle each `open` while the helper waits, and then says what the whole run
/// came to once the process has ended.
#[derive(Default)]
pub struct RunReader {
    progress: Progress,
    created_slug: Option<String>,
    install_slug: Option<String>,
    installed_slug: Option<String>,
    terminal: Option<Terminal>,
    problem: Option<UnknownReason>,
}

enum Terminal {
    Done(Done),
    Refused(Refusal),
}

impl RunReader {
    pub fn new() -> Self {
        Self::default()
    }

    /// What the accepted lines so far have shown.
    pub fn progress(&self) -> Progress {
        self.progress
    }

    /// Reads one standard output line and records it. Returns a decoded
    /// `Line::Event` for immediate handling only while every line so far has
    /// been readable and consistent. From the first unreadable, unknown or
    /// inconsistent line onward, `push` never hands out a later page or any
    /// other `Line::Event`: it returns `Line::Unreadable` on unreadable and
    /// inconsistent lines and on every later line (`Line::Unknown` is given
    /// only on the unknown event line itself). `finish` then reports
    /// `Outcome::Unknown` with the first cause. The same holds after `done`
    /// or `refused`.
    pub fn push(&mut self, bytes: &[u8]) -> Line {
        if self.problem.is_some() {
            return Line::Unreadable;
        }
        if self.terminal.is_some() {
            self.note(UnknownReason::AfterTerminal);
            return Line::Unreadable;
        }
        match line(bytes) {
            Line::Event(event) => match self.observe(&event) {
                Ok(()) => Line::Event(event),
                Err(reason) => {
                    self.note(reason);
                    Line::Unreadable
                }
            },
            other @ Line::Unknown(_) => {
                self.note(UnknownReason::UnknownEvent);
                other
            }
            Line::Unreadable => {
                self.note(UnknownReason::UnreadableLine);
                Line::Unreadable
            }
        }
    }

    /// Ends the run once its process has exited. `exit_code` is `None` when
    /// the process didn't exit with a code (for example it was killed).
    pub fn finish(mut self, exit_code: Option<i32>) -> Outcome {
        if let Some(reason) = self.problem {
            return Outcome::Unknown(reason);
        }
        let progress = self.progress;
        match self.terminal.take() {
            None => Outcome::Unknown(UnknownReason::MissingTerminal),
            Some(Terminal::Done(done)) => {
                if exit_code == Some(0) {
                    Outcome::Done(DoneOutcome { done, progress })
                } else {
                    Outcome::Unknown(UnknownReason::ExitCodeMismatch)
                }
            }
            Some(Terminal::Refused(refusal)) => {
                if exit_code.is_some_and(|code| code != 0) {
                    let bot = bot_state(&refusal, progress);
                    Outcome::Refused(RefusedOutcome {
                        refusal,
                        bot,
                        progress,
                    })
                } else {
                    Outcome::Unknown(UnknownReason::ExitCodeMismatch)
                }
            }
        }
    }

    fn note(&mut self, reason: UnknownReason) {
        if self.problem.is_none() {
            self.problem = Some(reason);
        }
    }

    fn observe(&mut self, event: &Event) -> Result<(), UnknownReason> {
        match event {
            Event::Open(OpenPage::Create { .. }) => {
                if self.progress.opened_create
                    || self.progress.created
                    || self.progress.opened_install
                    || self.progress.installed
                {
                    return Err(UnknownReason::OutOfOrder);
                }
                self.progress.opened_create = true;
            }
            Event::Open(OpenPage::Install { url }) => {
                if self.progress.opened_install
                    || self.progress.installed
                    || (self.progress.opened_create && !self.progress.created)
                {
                    return Err(UnknownReason::OutOfOrder);
                }
                let Some(slug) = install_slug(url) else {
                    return Err(UnknownReason::OutOfOrder);
                };
                if self.created_slug.as_deref().is_some_and(|s| s != slug) {
                    return Err(UnknownReason::SlugMismatch);
                }
                self.install_slug = Some(slug.to_owned());
                self.progress.opened_install = true;
            }
            Event::Created { slug, .. } => {
                if !self.progress.opened_create
                    || self.progress.created
                    || self.progress.opened_install
                    || self.progress.installed
                {
                    return Err(UnknownReason::OutOfOrder);
                }
                self.created_slug = Some(slug.clone());
                self.progress.created = true;
            }
            Event::Installed { slug } => {
                if self.progress.installed
                    || (self.progress.opened_create && !self.progress.created)
                {
                    return Err(UnknownReason::OutOfOrder);
                }
                if self.created_slug.as_deref().is_some_and(|s| s != slug)
                    || self.install_slug.as_deref().is_some_and(|s| s != slug)
                {
                    return Err(UnknownReason::SlugMismatch);
                }
                self.installed_slug = Some(slug.clone());
                self.progress.installed = true;
            }
            Event::Done(done) => {
                if !self.progress.installed {
                    return Err(UnknownReason::OutOfOrder);
                }
                if self.installed_slug.as_deref() != Some(done.slug.as_str())
                    || self
                        .created_slug
                        .as_deref()
                        .is_some_and(|s| s != done.slug.as_str())
                    || self
                        .install_slug
                        .as_deref()
                        .is_some_and(|s| s != done.slug.as_str())
                {
                    return Err(UnknownReason::SlugMismatch);
                }
                self.terminal = Some(Terminal::Done(done.clone()));
            }
            Event::Refused(refusal) => {
                if let Some(slug) = refusal.slug.as_deref() {
                    for known in [
                        self.created_slug.as_deref(),
                        self.install_slug.as_deref(),
                        self.installed_slug.as_deref(),
                    ]
                    .into_iter()
                    .flatten()
                    {
                        if known != slug {
                            return Err(UnknownReason::SlugMismatch);
                        }
                    }
                }
                self.terminal = Some(Terminal::Refused(refusal.clone()));
            }
        }
        Ok(())
    }
}

/// Reads whole output that is already in hand, as `RunReader` would, and ends
/// it with `exit_code`.
pub fn run<I, B>(lines: I, exit_code: Option<i32>) -> Outcome
where
    I: IntoIterator<Item = B>,
    B: AsRef<[u8]>,
{
    let mut reader = RunReader::new();
    for line in lines {
        reader.push(line.as_ref());
    }
    reader.finish(exit_code)
}

#[cfg(test)]
mod tests;
