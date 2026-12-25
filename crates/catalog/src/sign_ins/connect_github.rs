//! The GitHub connection as shown in Sign-ins & keys and in Projects. What
//! moves it from one state to the next is in [`run`].

pub mod run;

use crate::wire::connections::coverage::{Coverage, Reason};

/// Keep the current pages until the connection can be offered for real.
pub const OFFERED: bool = false;
pub const NAME: &str = "GitHub";
pub const KEY: &str = "apikey:github";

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
    Waiting,
    Connected {
        repositories: usize,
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
    /// the project list knows them.
    pub others: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Connect,
    ConnectAgain,
    UseKey,
    OpenAgain,
    Cancel,
    ChooseRepositories,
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
const NOT_WATCHED: &str = "Your Fonsos don't hear about issues and pull requests here yet.";

impl State {
    /// Whether some place offers `action` in this state. A button drawn for
    /// the state before can still be pressed once.
    pub fn takes(&self, action: Action) -> bool {
        use Action as A;
        match self {
            Self::Unknown => false,
            Self::NotConnected => {
                matches!(action, A::Connect | A::UseKey | A::OpenSignIns)
            }
            Self::Waiting | Self::Choosing => matches!(action, A::OpenAgain | A::Cancel),
            Self::Connected { .. } => matches!(
                action,
                A::ChooseRepositories | A::AskDisconnect | A::Disconnect | A::Keep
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

    pub fn sign_ins(&self, offered: bool, opened: bool, confirming: bool) -> Option<Row<'_>> {
        use Action as A;
        if !offered {
            return None;
        }
        let (status, dot, body) = match self {
            Self::Unknown => return None,
            Self::NotConnected => (
                "Not connected".into(),
                Dot::None,
                Words {
                    line: Some(
                        "Once it’s connected, your Fonsos hear about issues and pull requests in your projects within seconds.",
                    ),
                    quiet: Some(SERVER),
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
            Self::Connected { repositories } => (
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
                        buttons: &[A::ChooseRepositories, A::AskDisconnect],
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
            button: (!opened && matches!(self, Self::NotConnected)).then_some(A::Connect),
            opened: opened.then_some(body),
        })
    }

    /// What replaces the empty GitHub account notice, after the account list
    /// has finished loading and returned no accounts.
    pub fn new_project(&self, offered: bool) -> Option<Words<'_>> {
        use Action as A;
        if !offered {
            return None;
        }
        Some(match self {
            Self::Unknown | Self::Connected { .. } | Self::NotDisconnected { .. } => return None,
            Self::NotConnected => Words {
                title: Some("No GitHub account connected"),
                line: Some("Connect GitHub to choose one of your repositories."),
                quiet: Some(SERVER),
                buttons: &[A::Connect],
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
    /// repository. Nothing while either the connection or the repository
    /// isn't known, and while hearing starts by itself.
    pub fn project(&self, offered: bool, about: About<'_>) -> Option<ProjectLine> {
        let Coverage::NotCovered(reason) = about.coverage else {
            return None;
        };
        if !offered || *self == Self::Unknown {
            return None;
        }
        let only = |line: String| ProjectLine {
            line,
            quiet: None,
            button: None,
        };
        match reason {
            Reason::NotWatchedYet | Reason::NoProject | Reason::InvalidName => None,
            Reason::Other => Some(only(NOT_WATCHED.into())),
            Reason::SeveralProjects(all) => Some(only(several(all.len(), about.others))),
            Reason::NotReadable
                if about.key && matches!(self, Self::NotConnected | Self::Refused { .. }) =>
            {
                Some(ProjectLine {
                    button: Some(Action::OpenSignIns),
                    ..only("Your GitHub key can't read this repository.".into())
                })
            }
            Reason::NotReadable | Reason::NoSignIn | Reason::NotChosen => self.not_heard(),
        }
    }

    /// The line for a repository that the connection could bring, with what
    /// helps where the connection stands.
    fn not_heard(&self) -> Option<ProjectLine> {
        let (line, quiet, button) = match self {
            Self::Unknown | Self::NotWorking { .. } | Self::Refused { .. } => return None,
            Self::NotConnected => (NOT_WATCHED, Some(SERVER), Some(Action::Connect)),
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
    let names = match others {
        [] => return line,
        [name] => (*name).to_owned(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    };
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
/// named `project` has it already.
pub fn already_in(project: &str) -> String {
    format!(
        "This repository is already in the project {project}. With two projects, no Fonso hears about its issues and pull requests."
    )
}

const ASK_DISCONNECT: Words<'static> = Words {
    title: None,
    line: Some("Your Fonsos won't hear from GitHub any more, unless a key or a bot watches there."),
    quiet: None,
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
