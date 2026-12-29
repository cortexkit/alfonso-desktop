//! What the Catalog and Sign-ins & keys show of Service Connections'
//! overview (`crate::wire::connections`), without a window: a connection's
//! health on its plugin's Catalog row and side, and on its key's row; each
//! Alfonso's GitHub bot in a Bots group; each web search provider's searches
//! this month on its key's row, with the form that sets, changes or clears
//! its monthly limit; and when the overview is read again.
//!
//! A connection is matched to a Catalog plugin by its `plugin` package and
//! to a vault row by its `credential`, the vault's id of the row; a search
//! provider and a bot are matched to a vault row the same way. A search
//! provider's own connection may name no credential: it is then matched to
//! the provider's key through the provider's `connection_id`. A search
//! provider Service Connections lists as not connected is matched to no key.
//! A state this app doesn't know, or a connection not checked yet, shows
//! nothing.
//!
//! The tools a plugin's server lists through its connection, and the
//! changes the person makes to them, are in [`tools`].

use crate::clock::Zone;
use crate::gate::Operation;
use crate::model::{calendar_days, number};
use crate::sign_ins::add_permission::{self, At};
use crate::wire::Op;
use crate::wire::connections::{Bot, Connection, Health, LimitRefusal, LimitSet, Overview, Search};

pub mod added;
pub mod tools;

/// The side's section about a plugin's connection.
pub const CONNECTION: &str = "Connection";
/// The button that starts a sign-in again, or opens the sign-in's row.
pub const SIGN_IN_AGAIN: &str = "Sign in again\u{2026}";

/// A connection's health as a page shows it, in rising order of how much it
/// needs the person.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Shown {
    Working,
    SwitchedOff,
    NotWorking,
    /// It works, but the saved sign-in lacks permissions the plugin needs, so
    /// the service refuses some of what Fonsos ask of it. Only a plugin's
    /// page and row show this; a sign-in's own row stays as it is.
    NeedsPermission(At),
    NeedsSignIn,
}

impl Shown {
    /// The health a page shows for `health`: none for a connection not
    /// checked yet, or in a state this app doesn't know.
    pub fn of(health: Health) -> Option<Self> {
        match health {
            Health::Active => Some(Self::Working),
            Health::Revoked | Health::Disabled => Some(Self::SwitchedOff),
            Health::Degraded => Some(Self::NotWorking),
            Health::AuthRequired => Some(Self::NeedsSignIn),
            Health::Pending | Health::Unknown => None,
        }
    }

    /// As [`Shown::of`], for a plugin's own connection, which also says what
    /// permissions its saved sign-in lacks.
    fn of_plugin(connection: &Connection) -> Option<Self> {
        let shown = Self::of(connection.state)?;
        if shown != Self::Working || connection.missing_scopes.is_empty() {
            return Some(shown);
        }
        Some(
            connection
                .credential
                .as_deref()
                .and_then(At::of_credential)
                .map_or(shown, Self::NeedsPermission),
        )
    }

    /// Whether the connection answers, if not to all its plugin asks.
    pub fn works(self) -> bool {
        matches!(self, Self::Working | Self::NeedsPermission(_))
    }

    /// The words of the section's button.
    pub fn button(self) -> &'static str {
        match self {
            Self::NeedsPermission(_) => add_permission::ADD_PERMISSION,
            _ => SIGN_IN_AGAIN,
        }
    }

    /// The words on a list row. A working connection's row carries none.
    pub fn row_words(self) -> Option<&'static str> {
        match self {
            Self::Working => None,
            Self::SwitchedOff => Some("Switched off"),
            Self::NotWorking => Some("Not working right now"),
            Self::NeedsPermission(At::Google) => Some("Needs permission at Google"),
            Self::NeedsPermission(At::Slack) => Some("Needs permission at Slack"),
            Self::NeedsSignIn => Some("Needs a sign-in"),
        }
    }

    /// Whether the words warn (amber, with a dot), rather than state a fact
    /// in muted ink with no colour.
    pub fn warns(self) -> bool {
        matches!(
            self,
            Self::NotWorking | Self::NeedsPermission(_) | Self::NeedsSignIn
        )
    }
}

/// A plugin's connection as the Catalog shows it: its health, the vault
/// row of the sign-in or key it uses, if it names one, and the exact address
/// of the server it reaches, if Service Connections gives one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Matched<'a> {
    pub connection: &'a Connection,
    pub shown: Shown,
    pub credential: Option<&'a str>,
    pub url: Option<&'a str>,
    /// The connection, while the page says that its sign-in lacks
    /// permissions ([`Connection::missing`]).
    pub lacking: Option<&'a Connection>,
    /// Why it doesn't work, in Service Connections' own sentence, where it
    /// knows ([`Connection::problem`]).
    pub problem: Option<&'a str>,
}

impl Matched<'_> {
    /// An unbound connection could be new or have lost its sign-in. Only
    /// a named credential makes this a request to repeat that sign-in.
    pub fn button(&self) -> &'static str {
        if self.shown == Shown::NeedsSignIn && self.credential.is_none() {
            "Sign in…"
        } else {
            self.shown.button()
        }
    }
}

/// The cause of a connection that doesn't work, where one was given.
pub(crate) fn problem(connection: &Connection) -> Option<&str> {
    let known = connection.problem.as_deref();
    known.filter(|_| connection.state == Health::Degraded)
}

/// The most urgent health among the connections `matches` picks; of two
/// equally urgent, the first.
fn most_urgent<'a>(
    overview: &'a Overview,
    matches: impl Fn(&Connection) -> bool,
    shown: impl Fn(&Connection) -> Option<Shown>,
) -> Option<Matched<'a>> {
    overview
        .connections
        .iter()
        .filter(|connection| matches(connection))
        .filter_map(|connection| {
            shown(connection).map(|shown| Matched {
                connection,
                shown,
                credential: connection.credential.as_deref(),
                url: connection.url.as_deref(),
                lacking: matches!(shown, Shown::NeedsPermission(_)).then_some(connection),
                problem: problem(connection),
            })
        })
        .fold(None, |best: Option<Matched<'a>>, next| match best {
            Some(best) if best.shown >= next.shown => Some(best),
            _ => Some(next),
        })
}

/// The connection of the plugin package `package` (`@scope/name`), if one
/// names it in a state a page shows.
pub fn plugin<'a>(overview: &'a Overview, package: &str) -> Option<Matched<'a>> {
    most_urgent(
        overview,
        |connection| connection.plugin.as_deref() == Some(package),
        Shown::of_plugin,
    )
}

/// The health of the connections that use the vault row `credential`, if
/// one does in a state a page shows. A connection that names a credential is
/// matched by it alone. One that names none is matched when a search
/// provider whose key is `credential` names it as its connection, as a
/// search provider's connection kept by another module can be.
pub fn key(overview: &Overview, credential: &str) -> Option<Shown> {
    let named_by_search: Vec<&str> = linked(overview)
        .filter(|search| search.credential.as_deref() == Some(credential))
        .filter_map(|search| search.connection_id.as_deref())
        .collect();
    most_urgent(
        overview,
        |connection| match connection.credential.as_deref() {
            Some(own) => own == credential,
            None => named_by_search.contains(&connection.connection_id.as_str()),
        },
        |connection| Shown::of(connection.state),
    )
    .map(|matched| matched.shown)
}

/// How the section's headline reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Ok,
    Warn,
    Quiet,
}

/// What the vault's row for a connection's sign-in or key says, where the
/// connection names one the vault lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyFacts<'a> {
    /// The service's name, as the vault's row names it.
    pub name: Option<&'a str>,
    /// The account it is signed in as.
    pub account: Option<&'a str>,
    /// Sign in again starts the vault's sign-in in the browser, rather than
    /// only opening Sign-ins & keys.
    pub opens_browser: bool,
}

/// The side's Connection section for a plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub headline: String,
    pub tone: Tone,
    /// A quiet line between the headline and the button.
    pub before: Option<String>,
    /// The button ([`Shown::button`]), primary where the person has to act.
    pub button: Option<bool>,
    /// A quiet line under the button, or under the headline when there is
    /// none.
    pub after: Option<String>,
}

/// The side's Connection section for a plugin whose connection shows as
/// `shown`, using the sign-in or key `key`, with the cause `problem` where it
/// doesn't work and one is known.
pub fn section(shown: Shown, name: &str, key: KeyFacts<'_>, problem: Option<&str>) -> Section {
    let service = key.name.unwrap_or(name);
    let quiet = Section {
        headline: String::new(),
        tone: Tone::Quiet,
        before: None,
        button: None,
        after: None,
    };
    let signed_in = key
        .account
        .map(|account| format!("Signed in as {account}."));
    match shown {
        Shown::Working => Section {
            headline: "Working".into(),
            tone: Tone::Ok,
            after: signed_in,
            ..quiet
        },
        Shown::SwitchedOff => Section {
            headline: "Switched off".into(),
            ..quiet
        },
        // The service wasn't reached at all, so signing in again is no help.
        Shown::NotWorking if problem.is_some() => Section {
            headline: problem.unwrap_or_default().into(),
            tone: Tone::Warn,
            before: Some("It is checked again by itself.".into()),
            ..quiet
        },
        Shown::NotWorking => Section {
            headline: format!(
                "{service} can’t be reached, or its last check failed. It’s checked again by itself."
            ),
            tone: Tone::Warn,
            ..quiet
        },
        Shown::NeedsPermission(_) => Section {
            headline: shown.row_words().unwrap_or_default().into(),
            tone: Tone::Warn,
            button: Some(true),
            after: signed_in,
            ..quiet
        },
        Shown::NeedsSignIn => {
            let browser = key
                .opens_browser
                .then(|| format!("Choose where to open {service}\u{2019}s sign-in link."));
            let account = key
                .account
                .map(|account| format!("It was signed in as {account}."));
            let after = [browser, account]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            Section {
                headline: format!("{service} needs a sign-in. Until then, Fonsos can’t use it."),
                tone: Tone::Warn,
                button: Some(true),
                after: (!after.is_empty()).then_some(after),
                ..quiet
            }
        }
    }
}

// ---- Bots

/// The heading of the group of GitHub bots on Sign-ins & keys.
pub const BOTS: &str = "Bots";
pub const STATUS_FACT: &str = "Status";
pub const REPOSITORIES_FACT: &str = "Repositories";

/// A bot's row as Sign-ins & keys lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BotFace {
    /// The GitHub App's name.
    pub title: String,
    /// Whose bot it is, and whether it is off.
    pub sub: String,
    /// How many repositories it works in.
    pub count: String,
    /// It is on and was proved to work, so its mark is green.
    pub working: bool,
}

/// The row of `bot`, whose Alfonso is named `alfonso` when the fleet knows
/// it.
pub fn bot_face(bot: &Bot, alfonso: Option<&str>) -> BotFace {
    let whose = alfonso.map_or_else(
        || "GitHub bot".to_owned(),
        |name| format!("GitHub bot for {name}"),
    );
    let n = bot.repositories.len();
    BotFace {
        title: bot.app.clone(),
        sub: if bot.enabled {
            whose
        } else {
            format!("{whose} \u{b7} Off")
        },
        count: if n == 1 {
            "1 repository".into()
        } else {
            format!("{} repositories", number(n as f64))
        },
        working: bot.enabled && bot.proved_at_ms.is_some(),
    }
}

/// Whether `bot` works, and when that was last checked, as of `now` on the
/// calendar of `zone`.
pub fn bot_status(bot: &Bot, now: i64, zone: Zone) -> String {
    match (bot.enabled, bot.proved_at_ms) {
        (false, _) => "Off".into(),
        (true, None) => "Not checked yet".into(),
        (true, Some(at)) => format!("Working \u{b7} checked {}", ago(now, at, zone)),
    }
}

/// How long ago `then` was, in words: "just now", "2 hours ago", and by the
/// calendar of `zone` once a day has passed.
fn ago(now: i64, then: i64, zone: Zone) -> String {
    let minutes = (now - then).max(0) / 60_000;
    let plural = |n: i64, one: &str| {
        if n == 1 {
            format!("1 {one} ago")
        } else {
            format!("{n} {one}s ago")
        }
    };
    match minutes {
        0 => "just now".into(),
        m if m < 60 => plural(m, "minute"),
        m if m < 24 * 60 => plural(m / 60, "hour"),
        m => match calendar_days(now, then, zone) {
            // A day an hour longer than 24, when the clocks go back.
            ..=0 => plural(m / 60, "hour"),
            1 => "yesterday".into(),
            days => plural(days, "day"),
        },
    }
}

/// The repositories `bot` works in, one to a line, or "None".
pub fn repositories(bot: &Bot) -> Vec<&str> {
    if bot.repositories.is_empty() {
        vec!["None"]
    } else {
        bot.repositories.iter().map(String::as_str).collect()
    }
}

/// The quiet line under an opened bot.
pub fn bot_note(alfonso: Option<&str>) -> String {
    format!(
        "{} opens pull requests and comments as this bot. Changing its repositories isn\u{2019}t in the app yet.",
        alfonso.unwrap_or("Its Fonso")
    )
}

// ---- Search providers

pub const SEARCHES_FACT: &str = "Searches";
/// Service Connections counts the searches of this computer alone, and a limit
/// set here is held against that count. The same key on another computer has
/// its own.
pub const SEARCH_NOTE: &str = "CortexKit picks a search provider for each search by price and by what each has left this month. A limit stops this one on this computer at that count until the 1st.";
pub const SET_LIMIT: &str = "Set a monthly limit\u{2026}";
pub const CHANGE_LIMIT: &str = "Change the limit\u{2026}";

/// The search providers Service Connections connects to the key they name.
/// One it lists as not connected names no key in use, even with a limit
/// set: only the vault says which keys there are.
fn linked(overview: &Overview) -> impl Iterator<Item = &Search> {
    overview
        .search
        .iter()
        .filter(|search| search.connected != Some(false))
}

/// The search provider whose key is the vault row `credential`.
pub fn search<'a>(overview: &'a Overview, credential: &str) -> Option<&'a Search> {
    linked(overview).find(|search| search.credential.as_deref() == Some(credential))
}

/// How many of the vault's keys Service Connections connects to the
/// provider of `search`. Each connected key's listing carries the same
/// provider-wide count and limit, so they are never added up.
pub fn provider_keys(overview: &Overview, search: &Search) -> usize {
    let mut keys: Vec<&str> = linked(overview)
        .filter(|one| one.provider == search.provider)
        .filter_map(|one| one.credential.as_deref())
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys.len()
}

/// The line under an opened search key's count when several keys share its
/// provider: the count and limit are the provider's, not the key's.
pub fn covers_all(provider: &str) -> String {
    format!("This count and limit cover all {provider} accounts.")
}

/// Of the vault rows `listed`, in the order the list shows them, the ones
/// whose row shows its provider's searches this month: the first of each
/// provider's keys, so a count two keys share shows once.
pub fn summary_rows<'a>(
    overview: &Overview,
    listed: impl IntoIterator<Item = &'a str>,
) -> Vec<&'a str> {
    let mut providers: Vec<&str> = Vec::new();
    let mut rows = Vec::new();
    for id in listed {
        if let Some(found) = search(overview, id)
            && !providers.contains(&found.provider.as_str())
        {
            providers.push(&found.provider);
            rows.push(id);
        }
    }
    rows
}

fn count(n: Option<u64>) -> String {
    n.map_or_else(|| "\u{2014}".into(), |n| number(n as f64))
}

/// The searches this month at the end of the provider's row: none when the
/// count isn't given.
pub fn search_row(search: &Search) -> Option<String> {
    let used = search.used_this_month?;
    Some(match search.monthly_limit {
        Some(limit) => format!(
            "{} of {} this month",
            number(used as f64),
            number(limit as f64)
        ),
        None if used == 1 => "1 search this month".into(),
        None => format!("{} searches this month", number(used as f64)),
    })
}

/// The searches fact of an opened provider: this month's count, and the
/// limit with when the count starts again, or that there is none. The
/// count is kept per month in UTC, so the day it starts again is UTC's.
pub fn search_fact(search: &Search) -> String {
    let used = count(search.used_this_month);
    match search.monthly_limit {
        None => format!("{used} this month \u{b7} no monthly limit"),
        Some(limit) => {
            let mut words = format!("{used} of {} this month", number(limit as f64));
            if let Some(at) = search.month_starts_again_ms {
                let day = crate::model::day(at, Zone::Utc);
                if !day.is_empty() {
                    words.push_str(&format!(" \u{b7} starts again on {day}"));
                }
            }
            words
        }
    }
}

/// The button that opens the limit's form.
pub fn limit_button(search: &Search) -> &'static str {
    if search.monthly_limit.is_some() {
        CHANGE_LIMIT
    } else {
        SET_LIMIT
    }
}

// ---- The monthly limit's form

pub const LIMIT_FIELD: &str = "Monthly limit";
pub const LIMIT_PLACEHOLDER: &str = "Searches a month";
pub const SAVE_LIMIT: &str = "Save the limit";
pub const REMOVE_LIMIT: &str = "Remove the limit";
pub const CANCEL: &str = "Cancel";

pub const LIMIT_RANGE: &str = "Enter a whole number from 1 to 10,000,000.";

/// The limit typed in the form's field: a whole number of searches, which
/// may be written with thousands separators. `None` for anything else, which
/// leaves Save greyed.
pub fn parse_limit(text: &str) -> Option<u64> {
    let digits = if text.contains(',') {
        alfonso_wire::typed_number::normalize(text)?
    } else {
        // Keep accepting limits pasted with spaces or underscores between digits.
        std::borrow::Cow::Owned(
            text.trim()
                .chars()
                .filter(|c| !matches!(c, '_' | ' ' | '\u{a0}' | '\u{202f}'))
                .collect(),
        )
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    // Service Connections accepts a positive allowance. Only Remove sends null.
    digits
        .parse()
        .ok()
        .filter(|limit| (1..=10_000_000).contains(limit))
}

/// The operation one press on Save (or Remove the limit) authorises:
/// setting `provider`'s monthly limit to exactly `limit`, or clearing it.
/// It only narrows what a provider may spend, so it needs no check by this
/// computer beyond the press itself.
pub fn limit_operation(provider: &str, limit: Option<u64>) -> Operation {
    Operation {
        kind: Op::SearchSetMonthlyLimit.name(),
        target: format!("{}:{provider}", provider.len()),
        choice: limit.map_or_else(|| "none".into(), |limit| limit.to_string()),
    }
}

/// Why the limit didn't change, or may not have, in words for the person.
pub fn refusal_words(refusal: &LimitRefusal) -> &'static str {
    match refusal {
        LimitRefusal::InvalidRequest => LIMIT_RANGE,
        LimitRefusal::UnknownProvider => {
            concat!(
                crate::module_name!(PLEXUS),
                " no longer knows this search provider."
            )
        }
        LimitRefusal::StoreFailure => {
            concat!(
                crate::module_name!(PLEXUS),
                " couldn\u{2019}t save the limit, so nothing changed. You can try again."
            )
        }
        LimitRefusal::CallerNotAllowed => "This app can\u{2019}t change the limit.",
        LimitRefusal::Busy => crate::wire::BUSY_WRITE,
        LimitRefusal::Other => "Service Connections refused, so the limit didn\u{2019}t change.",
        LimitRefusal::Unreached => {
            concat!(
                crate::module_name!(PLEXUS),
                " can\u{2019}t be reached right now, so nothing changed."
            )
        }
        LimitRefusal::Unknown => {
            concat!(
                "The limit may or may not have changed. The line above shows what ",
                crate::module_name!(PLEXUS),
                " has now."
            )
        }
    }
}

/// Where the form is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Stage {
    Editing,
    /// The write numbered `id`, of `limit`, is on its way.
    Sending {
        id: u64,
        limit: Option<u64>,
    },
    /// The last write didn't change the limit, or may not have.
    Refused(&'static str),
}

/// The form that sets, changes or clears one search provider's monthly
/// limit, open under its key's row. A write goes out only at a press the
/// input gate lets through, never again by itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LimitForm {
    /// The vault row the form is open under.
    pub row: String,
    /// The provider's name in Service Connections.
    pub provider: String,
    /// Whether the provider had a limit when the form opened, which offers
    /// Remove the limit.
    pub had_limit: bool,
    pub stage: Stage,
}

impl LimitForm {
    pub fn new(row: &str, search: &Search) -> Self {
        Self {
            row: row.to_owned(),
            provider: search.provider.clone(),
            had_limit: search.monthly_limit.is_some(),
            stage: Stage::Editing,
        }
    }

    pub fn sending(&self) -> bool {
        matches!(self.stage, Stage::Sending { .. })
    }

    /// Notes the write numbered `id`, of `limit`, as on its way. False, and
    /// nothing to send, while another is: one press sends one write.
    pub fn send(&mut self, id: u64, limit: Option<u64>) -> bool {
        if self.sending() {
            return false;
        }
        self.stage = Stage::Sending { id, limit };
        true
    }

    /// The answer to the write numbered `id`. True when the form is done:
    /// the limit changed. An answer to a write this form didn't send, or
    /// no longer waits for, changes nothing.
    pub fn answered(&mut self, id: u64, answer: &Result<LimitSet, LimitRefusal>) -> bool {
        if !matches!(self.stage, Stage::Sending { id: sent, .. } if sent == id) {
            return false;
        }
        match answer {
            Ok(_) => true,
            Err(refusal) => {
                self.stage = Stage::Refused(refusal_words(refusal));
                false
            }
        }
    }

    /// The words under the form, after a write that didn't go through.
    pub fn refusal(&self) -> Option<&'static str> {
        match self.stage {
            Stage::Refused(words) => Some(words),
            _ => None,
        }
    }
}

// ---- Reading again

/// When the overview is read: as a page that shows it comes into sight,
/// and at each frame of the watch, whose frames come when a connection
/// changed (a new digest) or a search count did (the same digest, as counts
/// are left out of it). Reads never overlap: whatever asks for one while one
/// is out gets exactly one more after it answers.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Follow {
    /// The digest of the overview held, which the watch opens with.
    held: Option<String>,
    out: bool,
    again: bool,
}

impl Follow {
    /// Asks for a read. True when it starts now; while one is out, one more
    /// is noted to follow it.
    pub fn read(&mut self) -> bool {
        if self.out {
            self.again = true;
            false
        } else {
            self.out = true;
            true
        }
    }

    /// A watch frame came, naming the overview's digest now. True when a
    /// read starts now.
    pub fn frame(&mut self, _digest: &str) -> bool {
        self.read()
    }

    /// The read answered with the overview under `digest`, or failed
    /// (`None`), which keeps the digest held. True when the read noted
    /// while it was out starts now.
    pub fn answered(&mut self, digest: Option<&str>) -> bool {
        self.out = false;
        if let Some(digest) = digest {
            self.held = Some(digest.to_owned());
        }
        std::mem::take(&mut self.again) && self.read()
    }

    /// The digest of the overview held, once one was read.
    pub fn held(&self) -> Option<&str> {
        self.held.as_deref()
    }

    pub fn reading(&self) -> bool {
        self.out
    }
}

#[cfg(test)]
mod tests;
