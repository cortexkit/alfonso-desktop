//! A Fonso's own GitHub bot: what the GitHub row of its details says, the
//! question the sheet asks before the bot is made, the four steps that make
//! it, and what is said when it ends without one.
//!
//! [`Held`] is all of it the app knows. Whatever reads the vault or runs the
//! creation only has to fill it; the row and the sheet are drawn from it.

use std::collections::HashMap;

use crate::wire::connections::bot as wire;

pub const GITHUB: &str = "GitHub";
pub const CANCEL: &str = "Cancel";
pub const CONTINUE_ON_GITHUB: &str = "Continue on GitHub";
pub const WHERE: &str = "Where are the repositories?";
/// In the empty field for an organization.
pub const ITS_NAME: &str = "Its name on GitHub";
/// Beside Continue while what is typed can't be a name there.
pub const NOT_A_NAME: &str = "GitHub names have only letters, digits and single hyphens.";
pub const NEEDS_UPDATE: &str =
    "Going on with this bot needs a newer Credential Vault. Update CortexKit, then continue.";

const OWN: &str = "Your own account";
const ORGANIZATION: &str = "Organization";
const FIRST_OTHER: &str = "An organization";
const ANOTHER: &str = "Another organization";
const FOR_GOOD: &str = "This can’t be changed later.";
const OWNERS_ONLY: &str = "You need to be an owner of the organization.";

/// What the app knows about the Fonsos' bots.
#[derive(Clone, Debug, Default)]
pub struct Held {
    pub accounts: Accounts,
    pub bots: HashMap<String, Bot>,
}

/// One Fonso's bot, by the Fonso's id in [`Held::bots`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bot {
    /// None until it is known.
    pub standing: Option<Standing>,
    /// The bot's name on GitHub, also before there is a bot.
    pub login: Option<String>,
    /// The latest reply from Service Connections, separate from the setup command.
    pub connection: Option<wire::Bot>,
    /// Whether the setup command confirmed the GitHub notices destination.
    pub notices: Option<bool>,
    /// What stopped notice registration on this run of Alfonso, never saved to disk.
    pub notice_issue: Option<NoticeIssue>,
    /// Changes when a different setup decision is shown for this Fonso.
    pub revision: u64,
    /// Kept here, so closing the sheet loses nothing that was picked or
    /// typed.
    pub question: Question,
    /// The creation under way, or how it ended. It is the app's, not the
    /// sheet's: closing the sheet leaves it, and every window shows it.
    pub run: Option<Run>,
    /// What the process that still owns this Fonso's setup is doing.
    pub work: Option<Work>,
    /// The process has a browser page that the window may open again.
    pub page_open: bool,
    /// The exact slug this run is working on, once the helper has named it.
    pub run_slug: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Setup,
    Notices,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NoticeIssue {
    Refused(String),
    NeedsUpdate { last: String },
}

impl NoticeIssue {
    pub fn button(&self) -> Option<RowButton> {
        match self {
            Self::NeedsUpdate { .. } => Some(RowButton::OpenUpdates),
            Self::Refused(code)
                if matches!(
                    code.as_str(),
                    "relay_unavailable"
                        | "relay_registration_failed"
                        | "github_app_rotation_pending"
                        | "vault_unavailable"
                ) =>
            {
                Some(RowButton::TryAgain)
            }
            Self::Refused(_) => None,
        }
    }
}

/// How a Fonso stands on GitHub.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Standing {
    /// `key`: a GitHub key is saved, which it writes with as the person.
    NoBot {
        key: bool,
    },
    /// The bot is made, and no repositories are chosen for it yet.
    Unfinished,
    /// The request that allows it to write waits for an answer.
    Waiting,
    /// `repositories` is None while the number isn't known.
    Ready {
        login: String,
        repositories: Option<u64>,
    },
    /// None of its repositories is in one of the Fonso's projects.
    NoneInProjects {
        login: String,
    },
    /// Ready, but GitHub's notices don't arrive.
    Unheard {
        login: String,
    },
    Elsewhere {
        computer: String,
    },
    Disabled,
    Moving,
}

impl Standing {
    pub fn from_connection(
        bot: &wire::Bot,
        key: bool,
        computer: Option<&str>,
        notices: Option<bool>,
    ) -> Option<Self> {
        use wire::State;
        let login = || bot.slug.clone();
        Some(match &bot.state {
            State::None => Self::NoBot { key },
            State::SettingUp => Self::Unfinished,
            State::WaitingForApproval(_) => Self::Waiting,
            State::Ready { .. } if notices == Some(false) => Self::Unheard { login: login()? },
            State::Ready { repositories, .. } => Self::Ready {
                login: login()?,
                repositories: Some(repositories.len() as u64),
            },
            State::NoRepository => Self::NoneInProjects { login: login()? },
            State::Disabled => Self::Disabled,
            State::Moving => Self::Moving,
            State::Elsewhere => Self::Elsewhere {
                computer: computer.unwrap_or_default().into(),
            },
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowButton {
    Give,
    Continue,
    ShowRequest,
    OpenOnGitHub,
    ChooseRepositories,
    TryAgain,
    OpenUpdates,
}

impl RowButton {
    pub fn label(self, name: &str) -> String {
        match self {
            Self::Give => format!("Give {name} its own bot…"),
            Self::Continue => "Continue…".into(),
            Self::ShowRequest => "Show the request".into(),
            Self::OpenOnGitHub => "Open on GitHub".into(),
            Self::ChooseRepositories => "Choose repositories…".into(),
            Self::TryAgain => "Try again".into(),
            Self::OpenUpdates => "Open Updates".into(),
        }
    }
}

/// The GitHub row of a Fonso's details.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub words: String,
    /// Quieter words under them.
    pub quiet: Option<String>,
    /// The bot can't work until the person does something.
    pub needs: bool,
    pub button: Option<RowButton>,
}

impl Row {
    /// The app's process is still setting up the bot, even if the service
    /// has not seen it yet.
    pub fn setting_up() -> Self {
        Self {
            words: "Its bot is being set up".into(),
            quiet: None,
            needs: true,
            button: Some(RowButton::Continue),
        }
    }
}

/// The row for a Fonso that stands so on GitHub, or none while that isn't
/// known.
pub fn row(standing: Option<&Standing>) -> Option<Row> {
    let (words, quiet, needs, button) = match standing? {
        Standing::NoBot { key: true } => (
            "Writes as you".into(),
            Some("Its comments and commits on GitHub carry your name.".into()),
            false,
            Some(RowButton::Give),
        ),
        Standing::NoBot { key: false } => (
            "Doesn’t write on GitHub yet".into(),
            Some("With its own bot it can, under its own name.".into()),
            false,
            Some(RowButton::Give),
        ),
        Standing::Unfinished => (
            "Its bot isn’t finished".into(),
            None,
            true,
            Some(RowButton::Continue),
        ),
        Standing::Waiting => (
            "Its bot waits for your answer".into(),
            None,
            true,
            Some(RowButton::ShowRequest),
        ),
        Standing::Ready {
            login,
            repositories,
        } => (
            format!("Writes as {login}"),
            repositories.map(|count| {
                if count == 1 {
                    "1 repository".into()
                } else {
                    format!("{count} repositories")
                }
            }),
            false,
            Some(RowButton::OpenOnGitHub),
        ),
        Standing::NoneInProjects { login } => (
            format!("{login} can’t write anywhere yet"),
            None,
            true,
            Some(RowButton::ChooseRepositories),
        ),
        Standing::Unheard { login } => (
            format!("Writes as {login}, but doesn’t hear about new comments yet"),
            None,
            false,
            None,
        ),
        Standing::Elsewhere { computer } => (
            if computer.is_empty() {
                "Set up its bot in Alfonso on its own computer.".into()
            } else {
                format!("Set up its bot in Alfonso on {computer}.")
            },
            None,
            false,
            None,
        ),
        Standing::Disabled => ("Its bot is switched off here.".into(), None, false, None),
        Standing::Moving => (
            "Its bot can’t be set up while it moves.".into(),
            None,
            false,
            None,
        ),
    };
    Some(Row {
        words,
        quiet,
        needs,
        button,
    })
}

pub fn title(name: &str) -> String {
    format!("{name} gets its own bot on GitHub")
}

/// What a bot of its own changes, above the question.
pub fn intro(login: Option<&str>) -> String {
    let as_whom = login.map_or_else(String::new, |login| format!(", “{login}”"));
    format!(
        "Its comments, reviews and commits then carry its own name{as_whom}. You choose the repositories it works in."
    )
}

/// The person's accounts and organizations that are connected already.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accounts {
    pub own: Option<String>,
    pub organizations: Vec<String>,
}

/// Whose repositories the bot works in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Own,
    /// An organization that is connected already.
    Known(String),
    /// The organization whose name is typed.
    Typed,
}

/// The account the bot is made for, once the question is answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Owner {
    Own,
    Organization(String),
}

/// One row of the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub pick: Pick,
    pub label: String,
    /// Quieter words beside it: the account's name, or that it is an
    /// organization.
    pub quiet: Option<String>,
    pub picked: bool,
}

impl Choice {
    pub fn spoken(&self) -> String {
        match &self.quiet {
            Some(quiet) => format!("{}, {quiet}", self.label),
            None => self.label.clone(),
        }
    }
}

/// The person's half-made answer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Question {
    pick: Option<Pick>,
    pub typed: String,
}

impl Question {
    pub fn has_pick(&self) -> bool {
        self.pick.is_some()
    }

    pub fn pick(&mut self, pick: Pick) {
        self.pick = Some(pick);
    }

    /// What is picked. The person's own account is, unasked, where it is the
    /// only one connected.
    pub fn picked(&self, accounts: &Accounts) -> Option<Pick> {
        match &self.pick {
            Some(Pick::Known(login)) if !accounts.organizations.contains(login) => None,
            Some(pick) => Some(pick.clone()),
            None => {
                (accounts.own.is_some() && accounts.organizations.is_empty()).then_some(Pick::Own)
            }
        }
    }

    pub fn choices(&self, accounts: &Accounts) -> Vec<Choice> {
        let picked = self.picked(accounts);
        // By name, so the rows never change places between two reads.
        let mut known: Vec<&String> = accounts.organizations.iter().collect();
        known.sort_by_key(|login| (login.to_lowercase(), login.as_str()));
        known.dedup();
        let other = if known.is_empty() {
            FIRST_OTHER
        } else {
            ANOTHER
        };
        let choice = |pick: Pick, label: String, quiet: Option<String>| Choice {
            picked: picked.as_ref() == Some(&pick),
            pick,
            label,
            quiet,
        };
        std::iter::once(choice(Pick::Own, OWN.into(), accounts.own.clone()))
            .chain(known.into_iter().map(|login| {
                choice(
                    Pick::Known(login.clone()),
                    login.clone(),
                    Some(ORGANIZATION.into()),
                )
            }))
            .chain(std::iter::once(choice(Pick::Typed, other.into(), None)))
            .collect()
    }

    /// The account the bot is made for: Continue is on once there is one.
    pub fn owner(&self, accounts: &Accounts) -> Option<Owner> {
        match self.picked(accounts)? {
            Pick::Own => Some(Owner::Own),
            Pick::Known(login) => Some(Owner::Organization(login)),
            Pick::Typed => login(&self.typed).map(Owner::Organization),
        }
    }

    /// The lines under the rows. The one that always stands comes first, so
    /// that picking an organization moves nothing.
    pub fn terms(&self, accounts: &Accounts) -> String {
        match self.picked(accounts) {
            Some(Pick::Known(_) | Pick::Typed) => format!("{FOR_GOOD} {OWNERS_ONLY}"),
            Some(Pick::Own) | None => FOR_GOOD.into(),
        }
    }

    /// Whether what is typed can't become a name by typing on.
    pub fn mistyped(&self, accounts: &Accounts) -> bool {
        let typed = self.typed.trim();
        self.picked(accounts) == Some(Pick::Typed)
            && !typed.is_empty()
            && login(typed).is_none()
            // A hyphen at the end may only be the last key so far.
            && typed.strip_suffix('-').and_then(login).is_none()
            && !typing_address(typed)
    }
}

/// The most characters GitHub allows in a login.
const LONGEST_LOGIN: usize = 39;
const HOST: &str = "github.com/";

/// The login `text` names: one typed as it is, or the first part of an
/// address on github.com. None for anything GitHub gives no account as name.
pub fn login(text: &str) -> Option<String> {
    let text = text.trim();
    let login = match address(text) {
        Some(path) => {
            let mut parts = path.split('/').filter(|part| !part.is_empty());
            match parts.next()? {
                // An organization's settings and lists: github.com/orgs/acme/…
                "orgs" => parts.next()?,
                first => first,
            }
        }
        None => text,
    };
    let fits = !login.is_empty()
        && login.len() <= LONGEST_LOGIN
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !login.starts_with('-')
        && !login.ends_with('-')
        && !login.contains("--");
    fits.then(|| login.to_owned())
}

/// The login in a pasted address on github.com, which takes the address's
/// place in the field. None for a paste that is no such address.
pub fn pasted(text: &str) -> Option<String> {
    address(text.trim())?;
    login(text)
}

/// What follows the host in an address on github.com, without its query.
fn address(text: &str) -> Option<&str> {
    let rest = without_prefix(text, "https://")
        .or_else(|| without_prefix(text, "http://"))
        .unwrap_or(text);
    let rest = without_prefix(rest, "www.").unwrap_or(rest);
    let path = without_prefix(rest, HOST)?;
    path.split(['?', '#']).next()
}

fn without_prefix<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

/// Whether `typed` is the beginning of an address on github.com.
fn typing_address(typed: &str) -> bool {
    let typed = typed.to_ascii_lowercase();
    ["https://", "http://", ""].iter().any(|scheme| {
        ["www.", ""]
            .iter()
            .any(|www| format!("{scheme}{www}{HOST}").starts_with(&typed))
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    Create,
    Repositories,
    Allow,
    Ready,
}

impl Step {
    pub const ALL: [Self; 4] = [Self::Create, Self::Repositories, Self::Allow, Self::Ready];

    const fn words(self) -> &'static str {
        match self {
            Self::Create => "Create the bot on GitHub",
            Self::Repositories => "Choose the repositories",
            Self::Allow => "Allow what it may do",
            Self::Ready => "Ready",
        }
    }
}

/// One creation of a bot, from the first page on GitHub to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub at: Step,
    /// The request that allows the bot to write is there to be shown.
    pub request: bool,
    /// Why it ended at that step without a bot that can write.
    pub end: Option<End>,
}

/// An end without a bot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct End {
    pub code: String,
    message: Option<String>,
    /// The computer the Fonso lives on, for an end that names it.
    pub computer: Option<String>,
    /// The exact slug of the saved bot this end allows the person to continue.
    pub slug: Option<String>,
}

impl End {
    pub fn new(code: &str) -> Self {
        Self {
            code: code.into(),
            message: None,
            computer: None,
            slug: None,
        }
    }

    pub fn with_message(mut self, message: &str) -> Self {
        self.message = plain_message(message)
            .filter(|message| *message != self.code)
            .map(str::to_owned);
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunButton {
    /// Opens the page of the step under way again.
    OpenPageAgain,
    ShowRequest,
    ShowRequestAgain,
    Done,
    Close,
    /// Opens GitHub's page that the sentence beside it speaks of.
    OpenThatPage,
    StartAgain,
    Continue,
    TryAgain,
    OpenUpdates,
}

impl RunButton {
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenPageAgain => "Open the page again",
            Self::ShowRequest => "Show the request",
            Self::ShowRequestAgain => "Show the request again",
            Self::Done => "Done",
            Self::Close => "Close",
            Self::OpenThatPage => "Open that page",
            Self::StartAgain => "Start again",
            Self::Continue => "Continue",
            Self::TryAgain => "Try again",
            Self::OpenUpdates => "Open Updates",
        }
    }

    /// Whether it moves the bot on or ends the sheet, rather than opening a
    /// page in a browser that shows it already.
    pub const fn main(self) -> bool {
        !matches!(self, Self::OpenPageAgain | Self::OpenThatPage)
    }
}

/// The mark beside a step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Done,
    /// Under way: the person has something to do.
    Now,
    Failed,
    Later,
}

/// One step as the sheet shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLine {
    pub mark: Mark,
    /// The step, or in its place the sentence that says why it ended there.
    pub words: String,
    /// What to do now or more about why the run ended.
    pub line: Option<String>,
    /// The last is the one Return presses.
    pub buttons: Vec<RunButton>,
}

impl StepLine {
    pub fn spoken(&self) -> String {
        let mark = match self.mark {
            Mark::Done => "done",
            Mark::Now => "now",
            Mark::Failed => "failed",
            Mark::Later => "not done",
        };
        match self.line.as_deref() {
            Some(line) => format!("{}, {mark}: {line}", self.words),
            None => format!("{}, {mark}", self.words),
        }
    }
}

impl Run {
    pub const fn new() -> Self {
        Self::at(Step::Create)
    }

    /// A creation under way at `step`.
    pub const fn at(step: Step) -> Self {
        Self {
            at: step,
            request: false,
            end: None,
        }
    }

    /// The step a bot that was begun earlier goes on from, by how it stands.
    pub fn resumed(standing: &Standing) -> Option<Self> {
        match standing {
            Standing::Unfinished => Some(Self::at(Step::Repositories)),
            Standing::Waiting => Some(Self {
                request: true,
                ..Self::at(Step::Allow)
            }),
            _ => None,
        }
    }

    /// Whether nothing is left to do with it: the bot is ready, or it ended
    /// where only closing helps. The sheet then starts anew when it opens.
    pub fn over(&self) -> bool {
        match &self.end {
            Some(_) => self.ending("", None).2 == [RunButton::Close],
            None => self.at == Step::Ready,
        }
    }

    /// What a press on `button` makes of the run before anything answers.
    /// Returns whether it changed.
    pub fn press(&mut self, button: RunButton) -> bool {
        let next = match button {
            RunButton::StartAgain => Self::new(),
            // The repositories are chosen before anything is asked for, so
            // both ends Continue stands at go on there.
            RunButton::Continue => Self::at(Step::Repositories),
            RunButton::TryAgain => Self {
                end: None,
                ..self.clone()
            },
            _ => return false,
        };
        let changed = next != *self;
        *self = next;
        changed
    }

    /// The buttons of the step under way or of the end.
    pub fn buttons(&self) -> Vec<RunButton> {
        self.steps("", None)
            .into_iter()
            .flat_map(|step| step.buttons)
            .collect()
    }

    /// The four steps for the Fonso called `name`, whose bot GitHub calls
    /// `login`.
    pub fn steps(&self, name: &str, login: Option<&str>) -> Vec<StepLine> {
        Step::ALL
            .into_iter()
            .map(|step| {
                let plain = |mark| StepLine {
                    mark,
                    words: step.words().into(),
                    line: None,
                    buttons: Vec::new(),
                };
                if step < self.at {
                    return plain(Mark::Done);
                }
                if step > self.at {
                    return plain(Mark::Later);
                }
                if self.end.is_some() {
                    let (words, line, buttons) = self.ending(name, login);
                    return StepLine {
                        words,
                        line,
                        buttons,
                        ..plain(Mark::Failed)
                    };
                }
                let (mark, line, buttons): (_, String, &[RunButton]) = match step {
                    Step::Create => (
                        Mark::Now,
                        "GitHub’s page is filled in. Press Create there.".into(),
                        &[RunButton::StartAgain, RunButton::OpenPageAgain],
                    ),
                    Step::Repositories => (
                        Mark::Now,
                        "Choose them on GitHub’s next page.".into(),
                        &[RunButton::OpenPageAgain],
                    ),
                    Step::Allow if self.request => (
                        Mark::Now,
                        "Waiting for your answer.".into(),
                        &[RunButton::ShowRequest],
                    ),
                    Step::Allow => (Mark::Now, "The request comes in a moment.".into(), &[]),
                    Step::Ready => (
                        Mark::Done,
                        match login {
                            Some(login) => format!("{name} now writes on GitHub as {login}."),
                            None => format!("{name} now writes on GitHub under its own name."),
                        },
                        &[RunButton::Done],
                    ),
                };
                StepLine {
                    line: Some(line),
                    buttons: buttons.to_vec(),
                    ..plain(mark)
                }
            })
            .collect()
    }

    /// The sentence of an end, the program's words under it where the app has no
    /// sentence of its own for it, and its buttons.
    fn ending(&self, name: &str, login: Option<&str>) -> (String, Option<String>, Vec<RunButton>) {
        use RunButton as B;
        let Some(end) = &self.end else {
            return (String::new(), None, Vec::new());
        };
        if end.slug.is_some() {
            return (
                "The setup didn’t finish. You can continue with the same bot.".into(),
                None,
                vec![B::Continue],
            );
        }
        let (words, buttons): (String, &[B]) = match end.code.as_str() {
            "agent_held_elsewhere" => (
                match &end.computer {
                    Some(computer) => format!("{name} lives on {computer}. Set up its bot there."),
                    None => format!("{name} lives on another computer. Set up its bot there."),
                },
                &[B::Close],
            ),
            "github_app_agent_exists" => (
                match login {
                    Some(login) => format!("{name} has a bot already: {login}."),
                    None => format!("{name} has a bot already."),
                },
                &[B::Close],
            ),
            "github_app_code_invalid" => {
                ("GitHub’s page was open too long.".into(), &[B::StartAgain])
            }
            "github_app_conversion_unknown" => (
                format!(
                    "It isn’t known whether GitHub made the bot. If {} stands on GitHub’s page of your apps, delete it there first.",
                    login.map_or_else(|| "it".into(), |login| format!("“{login}”"))
                ),
                &[B::OpenThatPage, B::StartAgain],
            ),
            "create_not_finished" => (
                "GitHub didn’t send back an answer that CortexKit can use. The bot may exist on GitHub all the same. Look there before you start again.".into(),
                &[B::OpenThatPage, B::StartAgain],
            ),
            "github_app_unsaved" => (
                "GitHub made the bot, but it couldn’t be saved here. Delete it on GitHub, then start again.".into(),
                &[B::OpenThatPage, B::StartAgain],
            ),
            "install_not_finished" => {
                ("No repositories were chosen yet.".into(), &[B::Continue])
            }
            "multiple_installations" => (
                "The bot stands at more than one account on GitHub. Remove it from all but one, then continue.".into(),
                &[B::OpenThatPage, B::Continue],
            ),
            "approval_declined" => (
                "You didn’t allow it, so the bot can’t write yet.".into(),
                if self.request {
                    &[B::ShowRequestAgain]
                } else {
                    &[B::Close]
                },
            ),
            "vault_unavailable" => (
                "The Credential Vault doesn’t answer right now.".into(),
                &[B::TryAgain],
            ),
            "continue_needs_update" => (
                NEEDS_UPDATE.into(),
                &[B::OpenUpdates],
            ),
            "not_found" => (
                "The Credential Vault doesn’t have this bot any more. Look on GitHub’s page of your apps first.".into(),
                &[B::OpenThatPage, B::StartAgain],
            ),
            "github_identity_conflict" => (
                format!("{name} has another GitHub account, set by hand. Remove that one first, then try again."),
                &[B::TryAgain],
            ),
            "gone" => (
                format!("{name} isn’t here any more, so it can’t get a bot."),
                &[B::Close],
            ),
            "relay_slot_limit" => (
                "Your account has no room for the GitHub notices of another bot. Remove a bot that isn’t used any more, then try again.".into(),
                &[B::TryAgain],
            ),
            "fleet_unnamed" => (
                "This computer has no shared list of Fonsos and projects yet. To try again, run this in a terminal first: ck projects log enable".into(),
                &[B::TryAgain],
            ),
            "machine_id_missing" => (
                "This computer has no ID from CortexKit yet. To try again, run this in a terminal first: ck module restart claustrum".into(),
                &[B::TryAgain],
            ),
            "no_repositories_in_projects" => (
                "Its bot can’t write anywhere yet.".into(),
                &[B::Close],
            ),
            _ => {
                return (
                    format!("{name}’s bot couldn’t be finished."),
                    end.message.clone(),
                    vec![B::TryAgain],
                );
            }
        };
        (words, None, buttons.to_vec())
    }

    /// The line at the sheet's foot while the creation goes on by itself.
    pub fn goes_on(&self, name: &str) -> Option<String> {
        (self.end.is_none() && self.at != Step::Ready)
            .then(|| format!("Closing this doesn’t stop it. It goes on from {name}’s details."))
    }
}

/// A helper can supply plain words, but not another line or a link.
fn plain_message(message: &str) -> Option<&str> {
    if message.chars().take(301).count() > 300
        || message.chars().any(|c| {
            c.is_control()
                || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let message = message.trim();
    // Reject schemes, email addresses and bare hosts, not just clickable URLs.
    (!message.is_empty()
        && !message.split_whitespace().any(|word| {
            word.contains("//")
                || word.contains('@')
                || word
                    .split_once(':')
                    .is_some_and(|(_, rest)| !rest.is_empty())
                || word.match_indices(['.', '。', '．', '｡']).any(|(at, dot)| {
                    word[..at].ends_with(char::is_alphanumeric)
                        && word[at + dot.len()..].starts_with(char::is_alphanumeric)
                })
        }))
    .then_some(message)
}

impl Default for Run {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests;
