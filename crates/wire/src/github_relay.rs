//! What the installed `ck` says about the GitHub connection of the person's
//! CortexKit account: the lines of `ck account relay connect github --json`,
//! which connects it, and the one object that the same command's `status` and
//! `disconnect` print.
//!
//! Nothing here starts a process. Whoever has the address of a `link` line
//! can finish the connection in the person's place, so it is a [`Secret`]:
//! no debug print shows it, and the log takes only [`Event::name`].

use serde::Deserialize;

use crate::account_login::{Secret, name_for_log};

/// The one host whose pages connecting GitHub may open.
const GITHUB_HOST: &str = "github.com";

fn relay(command: &str) -> Vec<String> {
    ["account", "relay", command, "github", "--json"]
        .map(str::to_owned)
        .into()
}

/// The arguments that connect GitHub, or with `add_repositories` let the
/// person choose more repositories for the connection there is. `restart`
/// gives up an attempt saved by an earlier run and begins a new one.
pub fn connect_args(add_repositories: bool, restart: bool) -> Vec<String> {
    let mut args = relay("connect");
    args.extend(add_repositories.then(|| "--add-repositories".into()));
    args.extend(restart.then(|| "--restart".into()));
    args
}

/// The arguments that read whether GitHub is connected.
pub fn status_args() -> Vec<String> {
    relay("status")
}

/// The arguments that end the connection.
pub fn disconnect_args() -> Vec<String> {
    relay("disconnect")
}

/// One line of `ck account relay connect github --json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// GitHub's page, for the person to finish the connection on.
    Link(Secret),
    /// The program waits for the person. It says so again when they came
    /// back from GitHub without finishing; the same page still works then.
    Waiting,
    /// The program goes on with an attempt of an earlier run, whose page's
    /// address nobody kept.
    Resumed,
    /// GitHub is done and the connection is being stored.
    Saving,
    /// GitHub is connected, for this many repositories in all.
    Done {
        repositories: usize,
    },
    Refused(Refusal),
}

/// Why the program did nothing, or ended without connecting. `message` is
/// for people, but its later lines name commands for a terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub code: String,
    pub message: String,
}

/// The part of a message to show: its first line. The lines after it name
/// commands for a terminal.
fn first_line(message: &str) -> &str {
    message.lines().next().unwrap_or_default().trim()
}

impl Refusal {
    pub fn sentence(&self) -> &str {
        first_line(&self.message)
    }

    /// Whether the person said no in the browser. Before `ck account` 0.1.9
    /// that came as an ordinary refusal.
    pub fn declined(&self) -> bool {
        self.code == "declined"
    }

    /// Whether this computer is in no CortexKit account, which has to come
    /// first.
    pub fn signed_out(&self) -> bool {
        self.code == "account_login_required"
    }
}

impl Event {
    /// The event's name, which is all of it that may be logged.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Link(_) => "link",
            Self::Waiting => "waiting",
            Self::Resumed => "resumed",
            Self::Saving => "saving",
            Self::Done { .. } => "done",
            Self::Refused(_) => "refused",
        }
    }
}

/// What one line of the program's output came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Event(Event),
    /// An event this app doesn't know, by its name. A later `ck` may print
    /// more than this one, so it is passed over.
    Unknown(String),
    /// No event at all, or a known one without what it must carry. Nothing
    /// of the line is kept, because it may hold the page's address.
    Unreadable,
}

/// Every field any event has. None is required here, because which ones are
/// depends on the event.
#[derive(Deserialize)]
struct Raw {
    event: String,
    url: Option<Secret>,
    repositories: Option<usize>,
    code: Option<String>,
    message: Option<String>,
}

/// Reads one line of `ck account relay connect github --json`.
pub fn line(bytes: &[u8]) -> Line {
    let Ok(raw) = serde_json::from_slice::<Raw>(bytes) else {
        return Line::Unreadable;
    };
    let event = match raw.event.as_str() {
        "link" => raw.url.map(Event::Link),
        "waiting" => Some(Event::Waiting),
        "resumed" => Some(Event::Resumed),
        "saving" => Some(Event::Saving),
        "done" => raw
            .repositories
            .map(|repositories| Event::Done { repositories }),
        "refused" => raw
            .code
            .zip(raw.message)
            .map(|(code, message)| Event::Refused(Refusal { code, message })),
        other => return Line::Unknown(name_for_log(other)),
    };
    event.map_or(Line::Unreadable, Line::Event)
}

/// The address to open for a `link` event: an `https` page of GitHub, or
/// none. Another address could take the person anywhere, so it is never
/// opened.
pub fn github_page(url: &Secret) -> Option<&str> {
    let page = url::Url::parse(url.expose()).ok()?;
    (page.scheme() == "https"
        && page.host_str() == Some(GITHUB_HOST)
        && page.port().is_none()
        && page.username().is_empty()
        && page.password().is_none())
    .then(|| url.expose())
}

/// How the GitHub connection stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    NotConnected,
    /// Connected, for this many repositories in all.
    Connected {
        repositories: usize,
        /// GitHub's messages arrive at another of the person's computers.
        by_other: bool,
    },
    /// There is a connection, but GitHub's messages don't come through it.
    /// The first line of what `ck` says of that, or nothing.
    NeedsAttention {
        sentence: String,
    },
}

/// What `status` or `disconnect` answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Standing(Standing),
    /// The program said why it couldn't.
    Refused(Refusal),
    /// Nothing this app can read, as from a `ck` that doesn't know the
    /// question yet. It never means "not connected".
    Unreadable,
}

#[derive(Deserialize)]
struct RawAnswer {
    ok: bool,
    outcome: Option<RawOutcome>,
    error: Option<String>,
    message: Option<String>,
}

#[derive(Deserialize)]
struct RawOutcome {
    state: String,
    message: Option<String>,
    repository_count: Option<usize>,
    /// Sent only when it's true, and not at all by a `ck` that gives each
    /// computer a connection of its own.
    #[serde(default)]
    watched_by_other_computer: bool,
}

/// Reads the object that `status` or `disconnect` printed. Only `state` says
/// whether GitHub is connected: after a disconnect the accounts on GitHub
/// still stand in the answer beside it.
pub fn answer(stdout: &[u8]) -> Answer {
    let Ok(raw) = serde_json::from_slice::<RawAnswer>(stdout) else {
        return Answer::Unreadable;
    };
    if raw.ok {
        return raw
            .outcome
            .and_then(standing)
            .map_or(Answer::Unreadable, Answer::Standing);
    }
    raw.error.map_or(Answer::Unreadable, |code| {
        Answer::Refused(Refusal {
            code,
            message: raw.message.unwrap_or_default(),
        })
    })
}

fn standing(outcome: RawOutcome) -> Option<Standing> {
    match outcome.state.as_str() {
        "connected" => outcome
            .repository_count
            .map(|repositories| Standing::Connected {
                repositories,
                by_other: outcome.watched_by_other_computer,
            }),
        "not_connected" => Some(Standing::NotConnected),
        "needs_attention" => Some(Standing::NeedsAttention {
            sentence: first_line(outcome.message.as_deref().unwrap_or_default()).to_owned(),
        }),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
