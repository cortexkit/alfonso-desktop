//! The GitHub connection as shown in Sign-ins & keys and in Projects. What
//! moves it from one state to the next is in [`run`].

pub mod run;

use crate::phrases::and_list;
use crate::wire::connections::coverage::{Coverage, Ended, Reason};

pub const NAME: &str = "GitHub";
pub const KEY: &str = "apikey:github";

fn ended(account: &str, cause: Ended) -> String {
    match cause {
        Ended::AdminLeft => format!(
            "CortexKit's GitHub app is no longer connected to {account}, because you are no longer an administrator there. An administrator of {account} can connect it."
        ),
        Ended::AppRemoved => format!(
            "CortexKit's GitHub app was removed from {account} on GitHub. Install it there again to hear about its repositories."
        ),
        Ended::Moved => format!("{account} is connected to another CortexKit account now."),
        Ended::Disconnected => format!(
            "{account} was disconnected from CortexKit's GitHub app. Connect it again to hear about its repositories."
        ),
        Ended::Unknown => format!("CortexKit's GitHub app is no longer connected to {account}."),
    }
}

/// Nothing on this page helps before the other account lets go of it, so no
/// button stands beside it.
fn held_elsewhere(account: &str) -> String {
    format!(
        "{account} is connected to another CortexKit account. Connect GitHub again once it\u{2019}s free there."
    )
}

/// A named copy of the GitHub key can have a different id from the original.
pub fn is_github_key(row: &crate::wire::connectors::Connector) -> bool {
    row.kind == crate::wire::connectors::Kind::ApiKey
        && (row.id == KEY || row.provider.as_deref() == Some("github"))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Unknown,
    NotConnected,
    /// Not connected, because this app ended the connection while it has been
    /// running. GitHub still has CortexKit's app installed then, which the
    /// person can only change there.
    Disconnected,
    Waiting,
    Connected {
        repositories: usize,
        /// GitHub's messages arrive at another of the person's computers.
        by_other: bool,
    },
    /// Connected, while the person chooses more repositories on GitHub.
    Choosing,
    /// Connected once, but GitHub's messages don't come any more.
    NotWorking {
        sentence: String,
    },
    Refused {
        code: String,
        sentence: String,
    },
    /// A disconnect failed.
    NotDisconnected {
        sentence: String,
    },
}

/// The code of a refusal the app itself makes for a `ck` too old to be asked.
pub const UPDATE_FIRST: &str = "update_first";

/// What a project's page knows of its GitHub repository.
#[derive(Clone, Copy, Debug)]
pub struct About<'a> {
    pub coverage: &'a Coverage,
    /// Sign-ins & keys lists a GitHub key.
    pub key: bool,
    /// The names of the other projects that have the repository, as far as
    /// the project list knows them. While it is covered, those whose Fonsos
    /// hear about it as this project's do.
    pub others: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Connect,
    ConnectAgain,
    UseKey,
    OpenAgain,
    Cancel,
    /// Opens GitHub's own page, where an account that has CortexKit's app says
    /// which of its repositories the app may see.
    ChooseRepositories,
    /// Connects one more account or organization that has the app already.
    LinkAccount,
    AskDisconnect,
    Disconnect,
    Keep,
    TryAgain,
    SignIn,
    OpenSignIns,
}

impl Action {
    pub fn id(self) -> &'static str {
        match self {
            Self::Connect => "github-connect",
            Self::ConnectAgain => "github-connect-again",
            Self::UseKey => "github-use-key",
            Self::OpenAgain => "github-open-again",
            Self::Cancel => "github-cancel",
            Self::ChooseRepositories => "github-choose-repositories",
            Self::LinkAccount => "github-link-account",
            Self::AskDisconnect => "github-ask-disconnect",
            Self::Disconnect => "github-disconnect",
            Self::Keep => "github-keep",
            Self::TryAgain => "github-try-again",
            Self::SignIn => "github-sign-in",
            Self::OpenSignIns => "github-open-sign-ins",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Connect => "Connect GitHub",
            Self::ConnectAgain => "Connect again",
            Self::UseKey => "Use your own key…",
            Self::OpenAgain => "Open the page again",
            Self::Cancel => "Cancel",
            Self::ChooseRepositories => "Choose repositories…",
            Self::LinkAccount => "Link an account or organization…",
            Self::AskDisconnect => "Disconnect…",
            Self::Disconnect => "Disconnect",
            Self::Keep => "Keep",
            Self::TryAgain => "Try again",
            Self::SignIn => "Sign in…",
            Self::OpenSignIns => "Open Sign-ins & keys",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    None,
    Connected,
    NeedsSomething,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Row<'a> {
    pub status: String,
    pub dot: Dot,
    pub button: Option<Action>,
    pub opened: Option<Words<'a>>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Words<'a> {
    pub title: Option<&'static str>,
    pub line: Option<&'a str>,
    pub quiet: Option<&'static str>,
    /// Whether [`STILL_SENT`] stands here, with the link [`UNINSTALL`].
    pub uninstall: bool,
    pub buttons: &'static [Action],
}

#[derive(Debug, PartialEq, Eq)]
pub struct ProjectLine {
    pub line: String,
    pub quiet: Option<&'static str>,
    pub button: Option<Action>,
}

const WAITING: &str = "Waiting for GitHub…";
const COULD_NOT_CONNECT: &str = "Couldn't connect";
const NOT_WORKING: &str = "Not working right now";
const SERVER: &str = "Issues, comments and pull requests pass through CortexKit's server.";
/// Disconnecting ends the connection on this side alone. GitHub sends events
/// for as long as CortexKit's app is installed there.
pub const STILL_SENT: &str =
    "GitHub goes on sending events to CortexKit’s server until you uninstall the app there.";
/// The link beside it, to [`INSTALLATIONS`].
pub const UNINSTALL: &str = "Uninstall at GitHub…";
/// GitHub's page of the apps installed for the person's account.
pub const INSTALLATIONS: &str = "https://github.com/settings/installations";
/// Service Connections tells the Fonsos' automations of every event, but one
/// of them reads the repository only after the person has asked a Fonso to
/// watch it. So where GitHub is connected this says what is left to do.
pub const ASK_TO_WATCH: &str = "A Fonso reads new issues and pull requests once you ask it to, for example: “Watch our GitHub repository.”";
/// What the person can say, as [`ASK_TO_WATCH`] quotes it.
pub const WATCH: &str = "Watch our GitHub repository.";
/// The button that writes [`WATCH`] into a message box.
pub const PUT_IN_CHAT: &str = "Put it in the chat";
const WATCHED_BY_OTHER: &str = "Another of your computers watches GitHub right now.";
const NOT_WATCHED: &str = "Your Fonsos don't hear about issues and pull requests here yet.";

impl State {
    /// Whether some place offers `action` in this state. A button drawn for
    /// the state before can still be pressed once.
    pub fn takes(&self, action: Action) -> bool {
        use Action as A;
        match self {
            Self::Unknown => false,
            Self::NotConnected | Self::Disconnected => {
                matches!(action, A::Connect | A::UseKey | A::OpenSignIns)
            }
            Self::Waiting | Self::Choosing => matches!(action, A::OpenAgain | A::Cancel),
            Self::Connected { .. } => matches!(
                action,
                A::ChooseRepositories | A::LinkAccount | A::AskDisconnect | A::Disconnect | A::Keep
            ),
            Self::NotWorking { .. } => matches!(
                action,
                A::ConnectAgain | A::AskDisconnect | A::Disconnect | A::Keep
            ),
            Self::Refused { code, sentence } => {
                action == A::OpenSignIns || refused(code, sentence).buttons.contains(&action)
            }
            Self::NotDisconnected { .. } => matches!(action, A::TryAgain | A::Keep),
        }
    }

    pub fn sign_ins(&self, opened: bool, confirming: bool) -> Option<Row<'_>> {
        use Action as A;
        let (status, dot, body) = match self {
            Self::Unknown => return None,
            Self::NotConnected | Self::Disconnected => (
                "Not connected".into(),
                Dot::None,
                Words {
                    line: Some(
                        "Once it’s connected, your Fonsos hear about issues and pull requests in your projects within seconds.",
                    ),
                    quiet: Some(SERVER),
                    uninstall: *self == Self::Disconnected,
                    buttons: &[A::Connect, A::UseKey],
                    ..Words::default()
                },
            ),
            Self::Waiting | Self::Choosing => (
                WAITING.into(),
                if *self == Self::Choosing {
                    Dot::Connected
                } else {
                    Dot::None
                },
                Words {
                    line: Some("Finish on GitHub's page. This goes on by itself."),
                    buttons: &[A::OpenAgain, A::Cancel],
                    ..Words::default()
                },
            ),
            Self::Connected {
                repositories,
                by_other,
            } => (
                if *repositories == 1 {
                    "1 repository".into()
                } else {
                    format!("{repositories} repositories")
                },
                Dot::Connected,
                if confirming {
                    ASK_DISCONNECT
                } else {
                    Words {
                        line: by_other.then_some(WATCHED_BY_OTHER),
                        quiet: Some(ASK_TO_WATCH),
                        buttons: &[A::ChooseRepositories, A::LinkAccount, A::AskDisconnect],
                        ..Words::default()
                    }
                },
            ),
            Self::NotWorking { sentence } => (
                NOT_WORKING.into(),
                Dot::NeedsSomething,
                if confirming {
                    ASK_DISCONNECT
                } else {
                    Words {
                        line: said(sentence),
                        buttons: &[A::ConnectAgain, A::AskDisconnect],
                        ..Words::default()
                    }
                },
            ),
            Self::NotDisconnected { sentence } => (
                "Couldn't disconnect".into(),
                Dot::NeedsSomething,
                Words {
                    line: said(sentence),
                    buttons: &[A::TryAgain, A::Keep],
                    ..Words::default()
                },
            ),
            Self::Refused { code, sentence } => (
                COULD_NOT_CONNECT.into(),
                Dot::NeedsSomething,
                refused(code, sentence),
            ),
        };
        Some(Row {
            status,
            dot,
            button: (!opened && matches!(self, Self::NotConnected | Self::Disconnected))
                .then_some(A::Connect),
            opened: opened.then_some(body),
        })
    }

    /// What replaces the empty GitHub account notice, after the account list
    /// has finished loading and returned no accounts.
    pub fn new_project(&self) -> Option<Words<'_>> {
        use Action as A;
        Some(match self {
            Self::Unknown | Self::Connected { .. } | Self::NotDisconnected { .. } => return None,
            Self::NotConnected | Self::Disconnected => Words {
                title: Some("No GitHub account connected"),
                line: Some("Connect GitHub to choose one of your repositories."),
                quiet: Some(SERVER),
                buttons: &[A::Connect],
                ..Words::default()
            },
            Self::Waiting | Self::Choosing => Words {
                title: Some(WAITING),
                line: Some("Finish on GitHub's page. Your repositories appear here by themselves."),
                buttons: &[A::OpenAgain],
                ..Words::default()
            },
            Self::NotWorking { sentence } => Words {
                title: Some(NOT_WORKING),
                line: said(sentence),
                buttons: &[A::ConnectAgain],
                ..Words::default()
            },
            Self::Refused { code, sentence } => Words {
                title: Some(COULD_NOT_CONNECT),
                ..refused(code, sentence)
            },
        })
    }

    /// What a project's page says when its Fonsos hear nothing of its GitHub
    /// repository, or when those of other projects hear about it, too. Nothing
    /// while either the connection or the repository isn't known, and while
    /// hearing starts by itself.
    pub fn project(&self, about: About<'_>) -> Option<ProjectLine> {
        let only = |line: String| ProjectLine {
            line,
            quiet: None,
            button: None,
        };
        let reason = match about.coverage {
            Coverage::Unknown => return None,
            // This holds whatever is known of the connection.
            Coverage::Covered => return also_heard(about.others).map(only),
            Coverage::NotCovered(_) if *self == Self::Unknown => return None,
            Coverage::NotCovered(reason) => reason,
        };
        match reason {
            Reason::NotWatchedYet | Reason::NoProject | Reason::InvalidName => None,
            Reason::Other => Some(only(NOT_WATCHED.into())),
            Reason::AccountDisconnected { account, cause } => Some(only(ended(account, *cause))),
            Reason::AccountHeldElsewhere { account } => Some(only(held_elsewhere(account))),
            Reason::SeveralProjects(all) => Some(only(several(all.len(), about.others))),
            Reason::NotReadable
                if about.key
                    && matches!(
                        self,
                        Self::NotConnected | Self::Disconnected | Self::Refused { .. }
                    ) =>
            {
                Some(ProjectLine {
                    button: Some(Action::OpenSignIns),
                    ..only("Your GitHub key can't read this repository.".into())
                })
            }
            Reason::NotReadable | Reason::NoSignIn | Reason::NotChosen => self.not_heard(),
        }
    }

    /// Whether a project's page says [`ASK_TO_WATCH`] of a repository that
    /// `coverage` is known of: GitHub is connected, and its news of the
    /// repository comes, or comes soon by itself. Then nothing but the
    /// person's word is missing, and [`State::project`] says nothing.
    pub fn asks_to_watch(&self, coverage: &Coverage) -> bool {
        matches!(
            self,
            Self::Connected { .. } | Self::Choosing | Self::NotDisconnected { .. }
        ) && matches!(
            coverage,
            Coverage::Covered | Coverage::NotCovered(Reason::NotWatchedYet)
        )
    }

    /// The line for a repository that the connection could bring, with what
    /// helps where the connection stands.
    fn not_heard(&self) -> Option<ProjectLine> {
        let (line, quiet, button) = match self {
            Self::Unknown | Self::NotWorking { .. } | Self::Refused { .. } => return None,
            Self::NotConnected | Self::Disconnected => {
                (NOT_WATCHED, Some(SERVER), Some(Action::Connect))
            }
            Self::Waiting | Self::Choosing => (WAITING, None, None),
            Self::Connected { .. } | Self::NotDisconnected { .. } => {
                (NOT_WATCHED, None, Some(Action::ChooseRepositories))
            }
        };
        Some(ProjectLine {
            line: line.into(),
            quiet,
            button,
        })
    }
}

/// The line for a repository that other projects have, too, where the Fonsos
/// of each of them hear about it.
fn also_heard(others: &[&str]) -> Option<String> {
    let names = (!others.is_empty()).then(|| and_list(others))?;
    Some(format!("GitHub events also reach the Fonsos of {names}."))
}

/// What stands beside a repository's name that isn't its name on GitHub any
/// more.
pub fn renamed(now: &str) -> String {
    format!("On GitHub it\u{2019}s called {now} now.")
}

/// The line for a repository that `all` projects have, this one among them,
/// with the names known of the `others`.
fn several(all: usize, others: &[&str]) -> String {
    let projects = if all == 2 {
        "two projects"
    } else {
        "several projects"
    };
    let line = format!(
        "This repository belongs to {projects}, so no Fonso hears about its issues and pull requests."
    );
    if others.is_empty() {
        return line;
    }
    let names = and_list(others);
    // Some names can be missing, and then these aren't "the" others.
    let which = match (others.len() + 1 >= all, others.len()) {
        (true, 1) => "The other one is",
        (true, _) => "The others are",
        (false, 1) => "Another one is",
        (false, _) => "Others are",
    };
    format!("{line} {which} {names}.")
}

/// The line under the repository chosen for a new project, when the project
/// named `project` has it already. Whether the Fonsos of both will hear about
/// it depends on the version of Service Connections, which nothing says here.
/// The project's page says it once that is known ([`State::project`]).
pub fn already_in(project: &str) -> String {
    format!("This repository is already in the project {project}.")
}

const ASK_DISCONNECT: Words<'static> = Words {
    title: None,
    line: Some("Your Fonsos won't hear from GitHub any more, unless a key or a bot watches there."),
    // The vault copies the connection between computers that share their keys.
    quiet: Some("Your other computers that share their keys with this one won’t either."),
    uninstall: true,
    buttons: &[Action::Disconnect, Action::Keep],
};

/// A sentence from the program, which can have said nothing.
fn said(sentence: &str) -> Option<&str> {
    (!sentence.is_empty()).then_some(sentence)
}

fn refused<'a>(code: &str, sentence: &'a str) -> Words<'a> {
    let (line, buttons) = match code {
        "account_login_required" => (
            Some("Sign in to CortexKit first. GitHub's messages come to your account."),
            &[Action::SignIn][..],
        ),
        UPDATE_FIRST => (Some("Update CortexKit first."), &[][..]),
        _ => (said(sentence), &[Action::TryAgain][..]),
    };
    Words {
        line,
        buttons,
        ..Words::default()
    }
}

#[cfg(test)]
mod tests;
