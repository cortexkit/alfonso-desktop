//! Removing an installed local server from its page in the Catalog.
//!
//! One press on Remove, on the question that Remove… opens, authorises two
//! things: one `connections.remove_mcp`, for which Service Connections has
//! the person verify that it's them, and, only once that succeeded, one
//! `config.plan` and one `config.apply` that take the server's entry out of
//! the adapter's settings. The entry is found by its exact key. One that the
//! question said was missing is left alone, and so is one that is no longer
//! what it was at the press.
//!
//! When the first answer is lost, the overview says whether the server is
//! still there: nothing is sent again. When the second step fails, the server
//! is removed all the same, and the page says that its entry is left.
//!
//! The question names the Fonsos that lose the server. No single read says
//! who they are, so each Fonso on this computer is asked about once, as the
//! question opens. Until all have answered, and when one can't be read, it says
//! how many they are. Remove never waits for that.

use super::super::super::super::remove::{CANCEL, REMOVING};
use super::super::super::{field, local};
use super::*;
use crate::panes::computer_check::{VERIFY, WAITING};
use crate::panes::connections::tools::shared::Stamp;
use crate::phrases::and_list;
use crate::wire::Op;
use crate::wire::connections::Overview;
use crate::wire::connections::local_server::{Answer as Written, Refusal};
use crate::wire::plugin_access::{Access as Use, State};

/// The red button of the question.
pub const CONFIRM: &str = "Remove";
/// When Service Connections doesn't say how many Fonsos can use it.
pub const USERS: &str = "The Fonsos that use it can\u{2019}t use it any more.";
pub const TOOL_ANSWERS: &str = "What you allowed or blocked for its tools is deleted.";
const CONNECTION_GOES: &str = "The connection is removed from this computer.";
const SIGN_IN_STAYS: &str = "Its sign-in stays in Sign-ins & keys until you remove it there.";
pub const ENTRY_GOES: &str = "Its entry in this computer\u{2019}s MCP server settings goes, too. The program itself and its files stay.";
/// A removal that ended with everything as it was.
pub const NOTHING_REMOVED: &str = "Nothing was removed.";
pub const REMOVED: &str = "Removed.";
/// The server is removed, and its settings entry isn't.
pub const LEFT: &str = "Removed. Its entry is still in this computer\u{2019}s MCP server settings.";
/// The same when the settings couldn't be read afterwards.
pub const MAYBE_LEFT: &str =
    "Removed. Its entry may still be in this computer\u{2019}s MCP server settings.";
/// The button that leads to those settings.
pub const OPEN_SETTINGS: &str = "Open settings";
/// Why the button waits while Settings changes this computer's safety level.
pub const LEVEL_CHANGING: &str = "The safety level is being changed. Remove waits.";

/// How many Fonsos the question names before it counts the rest.
const NAMED: usize = 3;

/// A Fonso the question asks about, and whether it can use the server. None
/// until its read answered, and an error when that failed.
#[derive(Clone, Debug, PartialEq, Eq)]
struct User {
    agent: String,
    uses: Option<Result<bool, ()>>,
}

/// The server's entry in the settings, as the question knows it.
#[derive(Clone, Debug, PartialEq)]
enum Held {
    /// The settings hold none, so only the connection is removed.
    Missing,
    /// They hold this one, or one that couldn't be read (none).
    Entry(Option<Map<String, Value>>),
}

#[derive(Clone, Debug, PartialEq)]
enum Step {
    /// The question stands open.
    Asking,
    /// `connections.remove_mcp` is out.
    Removing(u64),
    /// Its answer was lost, and the overview is read. Only a read sent at the
    /// stamp or later counts.
    Settling(u64, Option<Stamp>),
    /// That read failed. A later one still settles it.
    Unknown(u64, Option<Stamp>),
    /// The server is removed, and the settings are read for its entry.
    Reading(u64),
    Planning(u64),
    Applying {
        press: u64,
        digest: String,
        asks: bool,
    },
    /// The apply's answer was lost, and the settings are read once more.
    Checking(u64),
    /// Nothing was removed, in these words.
    Kept(String),
    Gone(Entry),
}

/// What became of the settings entry of a removed server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Entry {
    Removed,
    Left,
    Unread,
}

/// The removal of one server, from its question to its end.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Removal {
    target: Target,
    package: String,
    name: String,
    /// The number of the question, which its reads carry.
    question: u64,
    users: Vec<User>,
    /// How many Fonsos can use it, when the overview says.
    count: Option<u64>,
    held: Held,
    step: Step,
    /// When the overview was asked for after the server was removed: one that
    /// is as new and lists the server means that it was installed again.
    gone_at: Option<Stamp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Program(String),
    Address(String),
}

impl Target {
    fn of(row: &Connection) -> Option<Self> {
        if row.local() {
            row.server.clone().map(Self::Program)
        } else if row.added() {
            row.url.clone().map(Self::Address)
        } else {
            None
        }
    }
}

impl Removal {
    /// Whether something of the press is still on its way.
    fn running(&self) -> bool {
        !matches!(
            self.step,
            Step::Asking | Step::Unknown(..) | Step::Kept(_) | Step::Gone(_)
        )
    }

    /// Which Fonsos lose the server, by the names `name` gives them. Their
    /// names only once every one of them has answered, so that the line
    /// changes once at most.
    fn users(&self, name: impl Fn(&str) -> String) -> Option<Users> {
        if self.count == Some(0) {
            return None;
        }
        let say = |who: &str| format!("{who} can\u{2019}t use it any more.");
        let counted = match self.count {
            None => USERS.into(),
            Some(1) => say("1 Fonso"),
            Some(many) => say(&format!("{many} Fonsos")),
        };
        let answered = self
            .users
            .iter()
            .all(|user| matches!(user.uses, Some(Ok(_))));
        let names: Vec<String> = self
            .users
            .iter()
            .filter(|user| answered && user.uses == Some(Ok(true)))
            .map(|user| name(&user.agent))
            .collect();
        let count = usize::try_from(self.count.unwrap_or(0)).unwrap_or(usize::MAX);
        let all = count.max(names.len());
        let named = (1..=names.len().min(NAMED))
            .rev()
            .map(|shown| {
                let mut who = names[..shown].to_vec();
                if all > shown {
                    who.push(format!("{} more", all - shown));
                }
                say(&and_list(&who))
            })
            .collect();
        Some(Users { counted, named })
    }
}

/// The question's line about the Fonsos that lose the server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Users {
    /// How many they are. It stands from the start, and stays when it can't be
    /// read who they are.
    pub counted: String,
    /// Their names, first as many as may be named and then fewer. The first
    /// that fits on one line takes the place of `counted`, so that nothing
    /// under it moves.
    pub named: Vec<String>,
}

/// The question, also while its press is under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    pub title: String,
    pub users: Option<Users>,
    pub lines: Vec<&'static str>,
    /// How far the press is.
    pub progress: Option<&'static str>,
    /// Beside the buttons, before a press: the person is asked to verify.
    pub verify: Option<&'static str>,
    pub confirm: Button,
    /// None once pressed: nothing can be taken back then.
    pub cancel: Option<&'static str>,
}

/// What the page shows of a server's removal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Removing {
    /// The question is open, in the window where it was asked for.
    Asking(Question),
    /// It was pressed: every window that shows the server shows this.
    Running(Question),
    /// Nothing was removed, for all that is known. The page is as before,
    /// with these words above Remove….
    Kept {
        words: String,
        /// Whether Check again stands beside them.
        check: bool,
    },
    /// The server is removed. Its page says so in place of everything else.
    Gone {
        name: String,
        words: &'static str,
        /// Whether a button leads to the settings that still hold its entry.
        settings: bool,
    },
}

/// What one press on Remove approves.
#[derive(Clone, Debug, PartialEq)]
pub struct Approval {
    connection: String,
    question: u64,
    held: Held,
    /// What the input gate is asked for.
    pub operation: Operation,
}

/// Why Service Connections did nothing, after the sentence that says so.
fn refused(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::ConfirmationUnavailable => {
            "This computer can\u{2019}t ask you to verify it\u{2019}s you right now."
        }
        Refusal::NotRunning => {
            "Service Connections isn\u{2019}t running right now. Try again in a moment."
        }
        Refusal::TooOld => {
            "Service Connections on this computer is too old for this. Update it first."
        }
        Refusal::ServerNotConfigured => MISSING,
        Refusal::AdapterUnavailable => {
            "The program that runs local servers isn\u{2019}t answering. Try again in a moment."
        }
        Refusal::AdapterProtocolError => {
            "The program that runs local servers gave an answer that can\u{2019}t be used."
        }
        Refusal::NeedsThisComputer => "This is done on the computer that runs the server.",
        Refusal::UnknownConnection => "Service Connections no longer has this server.",
        Refusal::NotAdded | Refusal::ServerChanged | Refusal::Other => {
            "Service Connections didn\u{2019}t take it."
        }
    }
}

/// `nothing`, which says that nothing was done, and why.
pub(super) fn because(nothing: &str, refusal: Refusal) -> String {
    format!("{nothing} {}", refused(refusal))
}

impl Sides {
    /// Whether the settings no longer hold the server of the overview's row
    /// `row`: as they say themselves, or while they can't tell, as Service
    /// Connections does.
    pub fn entry_missing(&self, row: &Connection) -> bool {
        match row.server.as_deref().map(|server| self.saved(server)) {
            Some(Err(Gap::Missing)) => true,
            Some(Err(Gap::Reading | Gap::Unread)) => {
                row.start_error.as_deref() == Some(NOT_CONFIGURED)
            }
            Some(Ok(_)) | None => false,
        }
    }

    /// Whether Remove… can be pressed for the server `server` now.
    pub fn can_remove(&self, server: &str) -> bool {
        self.link.is_some() && !self.held(server)
    }

    /// Whether a removal of `server` is under way.
    pub(super) fn removing(&self, server: &str) -> bool {
        self.removals.values().any(|removal| {
            matches!(&removal.target, Target::Program(program) if program == server)
                && removal.running()
        })
    }

    /// Whether any removal is under way, which may still change the settings.
    pub(super) fn removes(&self) -> bool {
        self.removals
            .values()
            .any(|removal| matches!(removal.target, Target::Program(_)) && removal.running())
    }

    fn target_available(&self, row: &Connection, target: &Target) -> bool {
        match target {
            Target::Program(program) => self.can_remove(program),
            Target::Address(_) => {
                self.link.is_some()
                    && self
                        .removals
                        .get(&row.connection_id)
                        .is_none_or(|removal| !removal.running())
            }
        }
    }

    pub fn can_remove_row(&self, row: &Connection) -> bool {
        Target::of(row).is_some_and(|target| self.target_available(row, &target))
    }

    /// Remove… was pressed for the server of `row`: opens its question and
    /// gives the reads that say which of the Fonsos `agents`, those on this
    /// computer, can use it. None while the button can't be pressed.
    pub fn ask_removal(&mut self, row: &Connection, agents: Vec<String>) -> Option<Vec<Request>> {
        let target = Target::of(row)?;
        if !self.target_available(row, &target) {
            return None;
        }
        let (package, fallback) = match &target {
            Target::Program(program) => (local::plugin(program), program.as_str()),
            Target::Address(_) => (row.plugin.clone()?, "MCP server"),
        };
        let name = row.name.clone().unwrap_or_else(|| fallback.to_owned());
        let question = self.number();
        let agents = if row.enabled_for == Some(0) {
            Vec::new()
        } else {
            agents
        };
        let reads = agents
            .iter()
            .map(|agent| Request::ReadUses {
                question,
                agent: agent.clone(),
            })
            .collect();
        self.removals.insert(
            row.connection_id.clone(),
            Removal {
                name,
                target,
                package,
                question,
                users: agents
                    .into_iter()
                    .map(|agent| User { agent, uses: None })
                    .collect(),
                count: row.enabled_for,
                held: Held::Missing,
                step: Step::Asking,
                gone_at: None,
            },
        );
        Some(reads)
    }

    /// The plugins `agent` can use, read for the question `question`, or none
    /// when they couldn't be read. True when the question changed.
    pub fn uses_answered(&mut self, question: u64, agent: &str, list: Option<&[Use]>) -> bool {
        let Some(removal) = self
            .removals
            .values_mut()
            .find(|removal| removal.question == question)
        else {
            return false;
        };
        let uses = list.ok_or(()).map(|list| {
            list.iter()
                .any(|one| one.package == removal.package && one.state == State::Granted)
        });
        let Some(user) = removal.users.iter_mut().find(|user| user.agent == agent) else {
            return false;
        };
        user.uses = Some(uses);
        removal.step == Step::Asking
    }

    /// Cancel, or the question's page is gone. True when something was
    /// forgotten: a pressed one goes on.
    pub fn close_removal(&mut self, connection: &str) -> bool {
        let open = self
            .removals
            .get(connection)
            .is_some_and(|removal| removal.step == Step::Asking);
        open && self.removals.remove(connection).is_some()
    }

    /// No window shows a local server any more: what the last press came to
    /// was read, and a question left open is closed.
    pub(super) fn forget_kept(&mut self) {
        self.removals.retain(|_, removal| {
            !matches!(removal.target, Target::Program(_))
                || !matches!(removal.step, Step::Asking | Step::Kept(_))
        });
    }

    fn held_entry(&self, row: &Connection) -> Held {
        if !row.local() || self.entry_missing(row) {
            return Held::Missing;
        }
        let entry = row
            .server
            .as_deref()
            .zip(self.settings.value())
            .and_then(|(server, settings)| settings.entries(server)[0].cloned());
        Held::Entry(entry)
    }

    /// What the page of the connection `connection` shows of its removal.
    /// `row` is its row in the overview, none once that no longer lists it,
    /// and `name` gives a Fonso's name by its id.
    pub fn removal(
        &self,
        connection: &str,
        row: Option<&Connection>,
        name: impl Fn(&str) -> String,
    ) -> Option<Removing> {
        let removal = self.removals.get(connection)?;
        let entry_goes = match &removal.step {
            Step::Asking => row.is_some_and(|row| row.local() && !self.entry_missing(row)),
            _ => removal.held != Held::Missing,
        };
        let question = |progress: Option<&'static str>| {
            let pressed = progress.is_some();
            let mut lines = Vec::new();
            if matches!(removal.target, Target::Address(_)) {
                lines.push(CONNECTION_GOES);
            }
            lines.push(TOOL_ANSWERS);
            lines.extend(entry_goes.then_some(ENTRY_GOES));
            if matches!(removal.target, Target::Address(_))
                && row.is_some_and(|row| row.credential.is_some())
            {
                lines.push(SIGN_IN_STAYS);
            }
            Question {
                title: format!("Remove {}?", removal.name),
                users: removal.users(&name),
                lines,
                progress: progress.filter(|words| *words != REMOVING),
                verify: (!pressed).then_some(VERIFY),
                confirm: Button {
                    label: if pressed { REMOVING } else { CONFIRM },
                    enabled: row.is_some_and(|row| self.removal_approval(row).is_some()),
                },
                cancel: (!pressed).then_some(CANCEL),
            }
        };
        Some(match &removal.step {
            Step::Asking => Removing::Asking(question(None)),
            Step::Removing(_) | Step::Applying { asks: true, .. } => {
                Removing::Running(question(Some(WAITING)))
            }
            Step::Settling(..)
            | Step::Reading(_)
            | Step::Planning(_)
            | Step::Applying { .. }
            | Step::Checking(_) => Removing::Running(question(Some(REMOVING))),
            Step::Unknown(..) => Removing::Kept {
                words: format!("Couldn\u{2019}t tell whether {} was removed.", removal.name),
                check: true,
            },
            Step::Kept(words) => Removing::Kept {
                words: words.clone(),
                check: false,
            },
            Step::Gone(entry) => {
                // The person may have taken the entry out since.
                let gone = match &removal.target {
                    Target::Program(server) => self.saved(server) == Err(Gap::Missing),
                    Target::Address(_) => true,
                };
                let (words, settings) = match entry {
                    Entry::Left if !gone => (LEFT, true),
                    Entry::Unread if !gone => (MAYBE_LEFT, true),
                    _ => (REMOVED, false),
                };
                Removing::Gone {
                    name: removal.name.clone(),
                    words,
                    settings,
                }
            }
        })
    }

    /// What Remove approves now for the server of `row`, or none while it
    /// can't be pressed. It waits for no read of who can use the server.
    pub fn removal_approval(&self, row: &Connection) -> Option<Approval> {
        let target = Target::of(row)?;
        let removal = self.removals.get(&row.connection_id)?;
        if removal.step != Step::Asking
            || removal.target != target
            || !self.target_available(row, &target)
        {
            return None;
        }
        if matches!(target, Target::Address(_))
            && (row.plugin.as_deref() != Some(&removal.package)
                || row.name.as_deref() != Some(&removal.name))
        {
            return None;
        }
        let held = self.held_entry(row);
        let mut choice = String::new();
        match &target {
            Target::Program(program) => field(&mut choice, program),
            Target::Address(_) => field(&mut choice, "server at an address"),
        }
        match &held {
            Held::Missing => field(&mut choice, "no entry"),
            Held::Entry(entry) => {
                field(&mut choice, "entry");
                if let Some(entry) = entry {
                    field(&mut choice, &canonical(&Value::Object(entry.clone())));
                }
            }
        }
        Some(Approval {
            connection: row.connection_id.clone(),
            question: removal.question,
            held,
            operation: Operation {
                kind: Op::ConnectionsRemoveMcp.name(),
                target: row.connection_id.clone(),
                choice,
            },
        })
    }

    /// The press the input gate let through for `approval`, which the caller
    /// made from the newest row: gives the one removal to send.
    pub fn press_removal(&mut self, approval: &Approval) -> Option<Request> {
        let press = self.number();
        let removal = self
            .removals
            .get_mut(&approval.connection)
            .filter(|removal| {
                removal.step == Step::Asking && removal.question == approval.question
            })?;
        removal.held = approval.held.clone();
        removal.step = Step::Removing(press);
        Some(Request::Remove {
            press,
            connection: approval.connection.clone(),
        })
    }

    /// The removal whose request, read or plan is numbered `press`.
    fn removal_of(&mut self, press: u64) -> Option<&mut Removal> {
        self.removals.values_mut().find(|removal| {
            matches!(
                &removal.step,
                Step::Removing(at)
                    | Step::Settling(at, _)
                    | Step::Unknown(at, _)
                    | Step::Reading(at)
                    | Step::Planning(at)
                    | Step::Applying { press: at, .. }
                    | Step::Checking(at) if *at == press
            )
        })
    }

    /// `connections.remove_mcp` of `press` answered.
    pub fn removed(&mut self, press: u64, answer: Written) -> Vec<Request> {
        let Some(removal) = self
            .removal_of(press)
            .filter(|removal| removal.step == Step::Removing(press))
        else {
            return Vec::new();
        };
        removal.step = match answer {
            Written::Done => return self.gone(press),
            Written::Lost | Written::Unchanged => Step::Settling(press, None),
            Written::Declined => {
                removal.step = Step::Kept(NOTHING_REMOVED.into());
                return Vec::new();
            }
            Written::NotSent(why) => Step::Kept(format!("{NOTHING_REMOVED} {why}")),
            Written::Refused(refusal) => Step::Kept(because(NOTHING_REMOVED, refusal)),
        };
        // Also after a refusal: the page may show a server that is gone.
        vec![Request::ReadOverview(press)]
    }

    /// The server of `press` is removed: now its entry goes, if there is one.
    fn gone(&mut self, press: u64) -> Vec<Request> {
        let check = self.number();
        let Some(removal) = self.removal_of(press) else {
            return Vec::new();
        };
        let mut requests = Vec::new();
        if removal.held == Held::Missing {
            removal.step = Step::Gone(Entry::Removed);
        } else {
            removal.step = Step::Reading(check);
            requests.push(Request::Settle { check });
        }
        requests.push(Request::ReadOverview(removal.question));
        requests
    }

    /// The overview read that [`Request::ReadOverview`] asked for went out at
    /// `at`, or couldn't (`went` false).
    pub(super) fn removal_overview_sent(&mut self, number: u64, at: Stamp, went: bool) {
        if let Some(removal) = self.removal_of(number) {
            if let Step::Settling(press, _) = removal.step {
                removal.step = if went {
                    Step::Settling(press, Some(at))
                } else {
                    Step::Unknown(press, Some(at))
                };
            }
        } else if let Some(removal) = self
            .removals
            .values_mut()
            .find(|removal| removal.question == number)
        {
            removal.gone_at = Some(at);
        }
    }

    /// An overview read sent at `sent` answered, or failed (none): it says
    /// what became of a removal whose answer was lost, and whether a removed
    /// server was installed again.
    pub(super) fn removal_overview(
        &mut self,
        sent: Stamp,
        overview: Option<&Overview>,
    ) -> (bool, Vec<Request>) {
        let listed = |connection: &str| {
            overview.map(|overview| {
                let there = overview
                    .connections
                    .iter()
                    .any(|row| row.connection_id == connection);
                (there, overview.connections_complete)
            })
        };
        let mut changed = false;
        let mut done = Vec::new();
        self.removals.retain(|connection, removal| {
            match removal.step {
                Step::Settling(press, Some(at)) | Step::Unknown(press, Some(at)) if sent >= at => {
                    removal.step = match listed(connection) {
                        Some((true, _)) => Step::Kept(format!(
                            "No answer came. {} is still installed.",
                            removal.name
                        )),
                        Some((false, true)) => {
                            done.push(press);
                            removal.step.clone()
                        }
                        Some((false, false)) | None => Step::Unknown(press, Some(at)),
                    };
                    changed = true;
                }
                Step::Gone(_)
                    if removal.gone_at.is_some_and(|at| sent >= at)
                        && matches!(listed(connection), Some((true, _))) =>
                {
                    changed = true;
                    return false;
                }
                _ => {}
            }
            true
        });
        let requests = done
            .into_iter()
            .flat_map(|press| self.gone(press))
            .collect();
        (changed, requests)
    }

    /// Check again: the overview is read once more, and nothing is sent.
    pub fn check_removal(&mut self, connection: &str) -> Option<Request> {
        let removal = self.removals.get_mut(connection)?;
        let Step::Unknown(press, _) = removal.step else {
            return None;
        };
        removal.step = Step::Settling(press, None);
        Some(Request::ReadOverview(press))
    }

    /// The settings `check` read, or none when they couldn't be read: the
    /// entry of a removed server is planned out of them, or found gone. None
    /// when the read was for something else.
    pub fn removal_settled(&mut self, check: u64, show: Option<&Show>) -> Option<Vec<Request>> {
        let settings = show.and_then(Settings::read);
        let press = self.last + 1;
        let removal = self.removal_of(check)?;
        let Target::Program(server) = &removal.target else {
            return None;
        };
        let first = match removal.step {
            Step::Reading(_) => true,
            Step::Checking(_) => false,
            _ => return None,
        };
        let Some(settings) = &settings else {
            removal.step = Step::Gone(Entry::Unread);
            return Some(Vec::new());
        };
        let [own, effective] = settings.entries(server);
        let there = settings.own.contains_key(server) || settings.effective.contains_key(server);
        let as_asked = match &removal.held {
            Held::Entry(Some(asked)) => own == Some(asked),
            _ => own.is_some() && effective.is_some(),
        };
        if !there {
            removal.step = Step::Gone(Entry::Removed);
            return Some(Vec::new());
        }
        if !first || !as_asked {
            removal.step = Step::Gone(Entry::Left);
            return Some(Vec::new());
        }
        removal.step = Step::Planning(press);
        let edit =
            DraftKey::new(MODULE_ID, Level::User).edit(entry::path(server), EditAction::Remove);
        self.last = press;
        Some(vec![Request::Plan {
            press,
            bases: BTreeMap::from([(MODULE_ID.to_owned(), settings.generation)]),
            edits: vec![edit],
        }])
    }

    /// Whether the plan or the apply numbered `press` is a removal's.
    pub(super) fn removal_plans(&self, press: u64) -> bool {
        self.removals.values().any(|removal| {
            removal.step == Step::Planning(press)
                || matches!(removal.step, Step::Applying { press: at, .. } if at == press)
        })
    }

    pub(super) fn removal_planned(&mut self, press: u64, answer: Planned) -> Vec<Request> {
        let Some(removal) = self.removal_of(press) else {
            return Vec::new();
        };
        let plans = match answer {
            Planned::Plans(plans) => plans,
            _ => Vec::new(),
        };
        if let [plan] = plans.as_slice()
            && let Target::Program(server) = &removal.target
            && takes_out(plan, &entry::path(server))
        {
            let digest = plan.digest.clone();
            removal.step = Step::Applying {
                press,
                digest: digest.clone(),
                asks: plan_asks(plan),
            };
            return vec![Request::Apply { press, digest }];
        }
        removal.step = Step::Gone(Entry::Left);
        plans
            .into_iter()
            .map(|plan| Request::Discard(plan.digest))
            .collect()
    }

    pub(super) fn removal_applied(&mut self, press: u64, answer: Answer) -> Vec<Request> {
        let check = self.number();
        let Some(removal) = self.removal_of(press) else {
            return Vec::new();
        };
        let Step::Applying { digest, .. } = &removal.step else {
            return Vec::new();
        };
        match answer {
            Answer::Applied(_) => {
                removal.step = Step::Gone(Entry::Removed);
                vec![Request::ReadSettings(self.ask_settings())]
            }
            Answer::Lost => {
                removal.step = Step::Checking(check);
                vec![Request::Settle { check }]
            }
            Answer::Declined | Answer::Changed | Answer::Failed(_) => {
                let discard = Request::Discard(digest.clone());
                removal.step = Step::Gone(Entry::Left);
                vec![discard]
            }
        }
    }
}

/// Whether `plan` takes the entry at `path` out of the settings and does
/// nothing else. A value it hides isn't one that is gone, so the plan's own
/// words for each new value are read.
fn takes_out(plan: &PlanView, path: &str) -> bool {
    let words = plan.raw["plan"]["changeset"]["fields"].as_array();
    let gone = |at: usize| {
        let new = words.and_then(|words| words.get(at)?.get("new"));
        new.is_some_and(|new| {
            new["kind"] == "absent" || (new["kind"] == "value" && new["value"].is_null())
        })
    };
    plan.can_apply()
        && !plan.nothing_to_approve
        && plan.waiting_modules.is_empty()
        && !plan.fields.is_empty()
        && plan.fields.iter().enumerate().all(|(at, field)| {
            field.module_id == MODULE_ID
                && field.project_id.is_none()
                && field
                    .path
                    .strip_prefix(path)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
                && gone(at)
        })
}
