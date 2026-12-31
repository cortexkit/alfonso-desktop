//! Whether Subconscious recognises the running copy of Alfonso, and what the
//! window shows when it doesn't.
//!
//! Subconscious can answer a connection without recognising the app behind
//! it: a development build nobody has trusted yet on macOS, or a copy that
//! was started directly on Windows or Linux. On macOS every module then
//! refuses that copy, so its workspace would be nothing but errors. On Windows
//! and Linux the launch check can offer to open the installed copy. If it
//! can't, the app uses [`Report::turned_away`] with what the modules answer:
//! an older service may still serve an unrecognised copy.
//!
//! [`Report::verdict`] decides between the workspace and the page from what
//! Subconscious said about this very connection. The page's words, its button
//! and the command it shows come from [`Page`] and [`RunningProgram`]. The
//! verdict is a diagnosis: it allows no call, and every write still needs the
//! person's own press.
//!
//! [`open_installed`] is what the page's "Open Alfonso again" asks for once
//! this copy has quit. [`trust`] has the rules of "Trust this build", for a
//! macOS development build.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::Duration;

use icu_properties::{CodePointMapData, props::GeneralCategory};
use subc_client_rs::{
    AppOpenError, AppOpenReply, CallError, ConsumerError, NotSentCause, SubcConsumer,
};
use subc_control::ConnectionDevBuild;
use subc_protocol::peer::OperatorApp;

use crate::gate::Operation;

pub mod trust;

use trust::{Approval, Stage};

/// The name Subconscious knows this app by.
const APP: &str = "alfonso-desktop";
/// The code Subconscious refuses to open the app with when the installed copy
/// failed its checks.
const FAILED_CHECKS: &str = "app_verification_failed";

/// The system whose rules apply. Passed in rather than read inside the
/// verdict, so every rule is tested on any computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    MacOs,
    WindowsOrLinux,
}

impl Platform {
    pub fn here() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::WindowsOrLinux
        }
    }
}

/// How Subconscious answered `connection.describe`, its account of the
/// connection it was asked on. A read that got no answer at all isn't here:
/// that try to connect failed, and there is nothing to judge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Description<'a> {
    /// An older Subconscious, which has no such check.
    NoSuchCheck,
    Refused,
    /// It answered, but the answer couldn't be decoded. A development-build
    /// report with a part missing does this to the whole answer. The client
    /// marks it with `NotSentCause::InvalidResponse`; a `NotSent` with any
    /// other cause is a failed try to connect.
    Unreadable,
    /// It hasn't finished looking at the program behind this connection, so it
    /// may still come to recognise it. Asked again a moment later, it can say
    /// more. An answer that names the app is finished in any case.
    Unfinished,
    Described {
        /// The app Subconscious recognised, with its process id.
        operator_app: Option<&'a OperatorApp>,
        /// What it found when the app is a macOS development build it didn't
        /// recognise.
        dev_build: Option<&'a ConnectionDevBuild>,
    },
}

impl Description<'_> {
    /// Whether to ask Subconscious next if the installed copy is ready to
    /// open. Only a description that names nothing leads there, and only on
    /// Windows and Linux, so the question never delays or spoils the start of
    /// a copy that was recognised.
    pub fn leads_to_launch_check(self, platform: Platform) -> bool {
        platform == Platform::WindowsOrLinux
            && matches!(
                self,
                Self::Described {
                    operator_app: None,
                    dev_build: None,
                }
            )
    }

    /// Whether to ask Subconscious next if it can be asked to trust this very
    /// build. Only a macOS development build it reports as untrusted, with its
    /// whole hash, leads there.
    pub fn leads_to_trust_check(self, platform: Platform) -> bool {
        platform == Platform::MacOs
            && matches!(
                self,
                Self::Described {
                    operator_app: None,
                    dev_build: Some(ConnectionDevBuild::Untrusted { cdhash }),
                } if Cdhash::read(cdhash).is_some()
            )
    }
}

/// How Subconscious answered whether the installed copy is ready to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaunchCheck<'a> {
    NotAsked,
    /// The answer left the check out, or an older Subconscious has none.
    Absent,
    Refused,
    /// No usable answer came back.
    Failed,
    /// Its answer's `reason`. New reasons can appear at any time, so only the
    /// two that say ready are taken to mean it.
    Reason(&'a str),
}

impl LaunchCheck<'_> {
    fn is_ready(self) -> bool {
        matches!(self, Self::Reason("ready_test_build" | "ready_release"))
    }
}

/// Everything the verdict is made from, all read on one connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Report<'a> {
    pub description: Description<'a>,
    pub launch_check: LaunchCheck<'a>,
    /// Whether trust in one exact build can be asked for over this connection
    /// ([`trust::ask`]). False when Subconscious wasn't asked, or didn't answer.
    pub can_ask: bool,
    /// This process's own id.
    pub pid: u32,
    pub platform: Platform,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Open the workspace. This doesn't say the copy was recognised: a copy
    /// Subconscious can't place opens too, because it may well work.
    Open,
    /// Show the page in place of the whole window.
    Recovery(Recovery),
}

/// Why the page stands in place of the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// A macOS development build that can be trusted, but isn't yet.
    Untrusted {
        cdhash: Cdhash,
        /// Whether the page can offer to ask for that trust itself.
        can_ask: bool,
    },
    /// This copy isn't recognised, and the installed one is ready to open.
    Installed,
    /// A macOS development build about which nothing more helpful is known.
    /// It carries its hash only when Subconscious reported a whole one.
    Unchecked { cdhash: Option<Cdhash> },
}

/// The hash by which macOS and Subconscious tell one signed build from
/// another: exactly 40 hexadecimal digits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cdhash(String);

impl Cdhash {
    pub fn read(text: &str) -> Option<Self> {
        (text.len() == 40 && text.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .then(|| Self(text.to_owned()))
    }

    /// The page's line that names the build, short enough to compare by eye.
    fn build_line(&self) -> String {
        format!("Build {}", &self.0[..16])
    }
}

impl Report<'_> {
    pub fn verdict(&self) -> Verdict {
        match (self.platform, self.description) {
            (Platform::MacOs, Description::Unreadable) => {
                Verdict::Recovery(Recovery::Unchecked { cdhash: None })
            }
            (
                Platform::MacOs,
                Description::Described {
                    operator_app,
                    dev_build: Some(build),
                },
            ) => {
                let cdhash = match build {
                    ConnectionDevBuild::Untrusted { cdhash } => Cdhash::read(cdhash),
                    _ => None,
                };
                Verdict::Recovery(match (operator_app, cdhash) {
                    (None, Some(cdhash)) => Recovery::Untrusted {
                        cdhash,
                        can_ask: self.can_ask,
                    },
                    // Recognised and untrusted at once contradict each other,
                    // so the page doesn't suggest trusting the build.
                    (_, cdhash) => Recovery::Unchecked { cdhash },
                })
            }
            (
                Platform::WindowsOrLinux,
                Description::Described {
                    operator_app: None,
                    dev_build: None,
                },
            ) if self.launch_check.is_ready() => Verdict::Recovery(Recovery::Installed),
            _ => Verdict::Open,
        }
    }

    /// Whether Subconscious says that it doesn't know this copy and that it
    /// can't open the installed one either, such as with a release list that
    /// it can't verify. The app can show a refusal for a copy the service knew
    /// before, or when a module has refused the unrecognised connection.
    pub fn turned_away(&self) -> bool {
        let forgotten = matches!(
            (self.platform, self.description),
            (
                Platform::WindowsOrLinux,
                Description::Described {
                    operator_app: None,
                    dev_build: None,
                },
            )
        );
        forgotten
            && matches!(self.launch_check, LaunchCheck::Reason(_))
            && !self.launch_check.is_ready()
    }

    /// For the log, when the workspace opens for a copy that wasn't positively
    /// recognised: what Subconscious reported. `None` when it was recognised,
    /// or when the page shows instead. The names are all fixed here, so no
    /// text or hash from Subconscious can reach the log through them.
    pub fn opened_unrecognised(&self) -> Option<&'static str> {
        if self.verdict() != Verdict::Open {
            return None;
        }
        Some(match self.description {
            Description::NoSuchCheck => "no such check",
            Description::Refused => "the check was refused",
            Description::Unreadable => "the answer was unreadable",
            Description::Unfinished => "its check of this copy didn’t finish",
            Description::Described {
                operator_app: Some(app),
                dev_build: None,
            } => {
                if app.app != APP {
                    "recognised as another app"
                } else if app.pid != self.pid {
                    "recognised as another process"
                } else if app.pid == 0 {
                    "recognised without a process id"
                } else {
                    return None;
                }
            }
            Description::Described {
                operator_app: Some(_),
                dev_build: Some(_),
            } => "recognised and also reported as a development build",
            Description::Described {
                operator_app: None,
                dev_build: Some(build),
            } => match build {
                ConnectionDevBuild::Untrusted { .. } => "an untrusted development build",
                ConnectionDevBuild::Ineligible { .. } => "an ineligible development build",
                ConnectionDevBuild::Unavailable { .. } => {
                    "a development build that could not be checked"
                }
                _ => "a development build with an unknown status",
            },
            Description::Described {
                operator_app: None,
                dev_build: None,
            } => match self.launch_check {
                LaunchCheck::NotAsked => "not recognised",
                LaunchCheck::Absent => "not recognised, no launch check",
                LaunchCheck::Refused => "not recognised, launch check refused",
                LaunchCheck::Failed => "not recognised, launch check failed",
                LaunchCheck::Reason(reason) => match reason {
                    "not_trusted" => "not recognised, launch check not_trusted",
                    "app_not_installed" => "not recognised, launch check app_not_installed",
                    "app_unknown" => "not recognised, launch check app_unknown",
                    "already_running" => "not recognised, launch check already_running",
                    "index_missing" => "not recognised, launch check index_missing",
                    "digest_mismatch" => "not recognised, launch check digest_mismatch",
                    "digest_changed" => "not recognised, launch check digest_changed",
                    "below_floor" => "not recognised, launch check below_floor",
                    "install_unreadable" => "not recognised, launch check install_unreadable",
                    _ => "not recognised, launch check with another reason",
                },
            },
        })
    }
}

/// The page's second button, in every state. It opens the doctor, the app's
/// own look at what is wrong on this computer.
pub const CHECK_COMPUTER: &str = "Check this computer";
/// What a screen reader says for the icon that copies the command.
pub const COPY_COMMAND: &str = "Copy the command";

/// What the page says and offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Page {
    /// The build can be trusted from a terminal, with this command.
    Untrusted {
        command: String,
        build: String,
    },
    /// Trust in the build can be asked for from the page, or was.
    Approval {
        stage: Stage,
        /// Shown beside a stage it helps with.
        command: Option<String>,
        build: String,
    },
    Installed,
    Restarted,
    Unchecked {
        build: Option<String>,
    },
}

/// The page's first button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    /// Connects anew: an open connection never becomes recognised.
    CheckAgain,
    /// Quits this copy and has Subconscious open the installed one.
    OpenAgain,
    /// Asks Subconscious to trust this build, which has the system ask the
    /// person.
    Trust,
    /// Takes no press: the person's answer is awaited.
    Waiting,
}

impl Button {
    pub fn label(self) -> &'static str {
        match self {
            Self::CheckAgain => "Check again",
            Self::OpenAgain => "Open Alfonso again",
            Self::Trust => "Trust this build",
            Self::Waiting => "Waiting for approval…",
        }
    }
}

impl Operation {
    /// Quit this copy and open the installed one, which is one write: the
    /// request to Subconscious that follows the quit.
    pub fn open_installed() -> Self {
        Self {
            kind: "app.open",
            target: APP.into(),
            choice: Button::OpenAgain.label().into(),
        }
    }
}

/// How long [`open_installed`] waits, first for a connection and then for the
/// answer. This copy has quit by then, so nothing shows that it still waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub connection: Duration,
    pub answer: Duration,
}

impl Limits {
    pub const AFTER_THE_QUIT: Self = Self {
        connection: Duration::from_secs(5),
        // The service may place an update or ask the person to verify a
        // test build. Giving up early doesn't cancel that launch.
        answer: super::CONFIRMATION_TIMEOUT,
    };

    async fn opening<T>(self, reply: impl Future<Output = T>) -> Result<T, NotOpened> {
        tokio::time::timeout(self.answer, reply)
            .await
            .map_err(|_| NotOpened::NoAnswerInTime)
    }
}

/// Why nothing says that the installed copy opens.
#[derive(Debug)]
pub enum NotOpened {
    /// This copy couldn't start what a connection runs on, so it made none.
    NotStarted(std::io::Error),
    NoConnection(ConsumerError),
    NoConnectionInTime,
    /// Subconscious refused, or the request or its answer was lost.
    Failed(AppOpenError),
    /// Subconscious may have the request, and may still open the copy.
    NoAnswerInTime,
}

impl NotOpened {
    /// What the person is told, once, now that this copy's window is gone. It
    /// says that nothing opens only when that is certain, since a second copy
    /// started beside one that is opening helps nobody. The launcher tells the
    /// same in the same cases, in its own words.
    pub fn sentence(&self) -> String {
        const CLOSED: &str = "Alfonso closed but couldn’t open again. Open it from your apps.";
        let in_doubt = |error: &dyn std::fmt::Display| {
            format!(
                "Alfonso may already be opening: CortexKit didn’t answer{error}. If it \
                 doesn’t appear, open it again."
            )
        };
        match self {
            Self::NotStarted(_) | Self::NoConnection(_) | Self::NoConnectionInTime => CLOSED.into(),
            Self::NoAnswerInTime => in_doubt(&""),
            Self::Failed(AppOpenError::Refused { code, message }) if code == FAILED_CHECKS => {
                format!(
                    "Alfonso wasn’t opened: CortexKit couldn’t confirm that the installed copy is \
                     genuine ({message}). Install Alfonso again."
                )
            }
            Self::Failed(AppOpenError::Refused { .. }) => CLOSED.into(),
            // The client files an answer it can't read under "not sent" as
            // well, though the request arrived. Its own words for the whole
            // error would then say that nothing was sent, so only the cause
            // is quoted.
            Self::Failed(AppOpenError::Call(error @ CallError::NotSent(cause))) => {
                match error.not_sent_cause() {
                    Some(NotSentCause::InvalidResponse) => in_doubt(&format_args!(" ({cause})")),
                    _ => CLOSED.into(),
                }
            }
            Self::Failed(error) => in_doubt(&format_args!(" ({error})")),
        }
    }
}

/// Asks Subconscious, over `connection`, to open the installed copy: one
/// request at most, whatever becomes of it. Subconscious starts the copy it
/// verified itself, which is why it recognises it, and nothing of this copy
/// is passed on to it.
pub async fn open_installed(
    connection: impl Future<Output = Result<SubcConsumer, ConsumerError>>,
    limits: Limits,
) -> Result<AppOpenReply, NotOpened> {
    let consumer = tokio::time::timeout(limits.connection, connection)
        .await
        .map_err(|_| NotOpened::NoConnectionInTime)?
        .map_err(NotOpened::NoConnection)?;
    limits
        .opening(consumer.app_open(APP))
        .await?
        .map_err(NotOpened::Failed)
}

impl Recovery {
    /// The page for this state. `command` is what
    /// [`RunningProgram::trust_command`] gave. It is shown only for an
    /// untrusted build; without one, that build gets the neutral words, since
    /// there is nothing to tell the person to run. `approval` is what the
    /// person's attempt to have the build trusted has come to. A copy the
    /// service recognised before doesn't need instructions about its launcher.
    pub fn page(
        &self,
        command: Option<String>,
        approval: &Approval,
        recognised_before: bool,
    ) -> Page {
        if let Self::Untrusted { cdhash, can_ask } = self
            && let Some(stage) = approval.stage(*can_ask, command.is_some())
        {
            return Page::Approval {
                stage,
                command: command.filter(|_| stage.shows_command()),
                build: cdhash.build_line(),
            };
        }
        match (self, command) {
            (Self::Untrusted { cdhash, .. }, Some(command)) => Page::Untrusted {
                command,
                build: cdhash.build_line(),
            },
            (Self::Untrusted { cdhash, .. }, None) => Page::Unchecked {
                build: Some(cdhash.build_line()),
            },
            (Self::Installed, _) if recognised_before => Page::Restarted,
            (Self::Installed, _) => Page::Installed,
            (Self::Unchecked { cdhash }, _) => Page::Unchecked {
                build: cdhash.as_ref().map(Cdhash::build_line),
            },
        }
    }
}

impl Page {
    pub fn heading(&self) -> &'static str {
        match self {
            Self::Untrusted { .. } => Stage::Offer.heading(),
            Self::Approval { stage, .. } => stage.heading(),
            Self::Restarted => "CortexKit was restarted",
            Self::Installed => "Open Alfonso from its launcher",
            Self::Unchecked { .. } => "Alfonso couldn’t check this build",
        }
    }

    /// The sentence under the heading.
    pub fn line(&self) -> &'static str {
        match self {
            Self::Untrusted { .. } => {
                "Alfonso can’t request approval here. Run this command in a terminal on this computer, then check again."
            }
            Self::Approval { stage, .. } => stage.line(),
            Self::Restarted => {
                "Open Alfonso again to go on. Your windows and unsent text come back."
            }
            Self::Installed => {
                "CortexKit can verify the installed copy of Alfonso. Open that copy to continue."
            }
            Self::Unchecked { .. } => "Check again to see if this copy can connect to CortexKit.",
        }
    }

    /// The command to show, and to copy exactly as it is here.
    pub fn command(&self) -> Option<&str> {
        match self {
            Self::Untrusted { command, .. } => Some(command),
            Self::Approval { command, .. } => command.as_deref(),
            Self::Installed | Self::Restarted | Self::Unchecked { .. } => None,
        }
    }

    /// The line that names the build.
    pub fn build(&self) -> Option<&str> {
        match self {
            Self::Untrusted { build, .. } => Some(build),
            Self::Approval { stage, build, .. } => {
                (*stage != Stage::Trusted).then_some(build.as_str())
            }
            Self::Installed | Self::Restarted => None,
            Self::Unchecked { build } => build.as_deref(),
        }
    }

    /// What a screen reader is told when the page comes to say it: how the
    /// person's attempt goes, or how it ended.
    pub fn news(&self) -> Option<String> {
        match self {
            Self::Approval {
                stage: Stage::Offer,
                ..
            } => None,
            Self::Approval {
                stage: stage @ Stage::Trusted,
                ..
            } => Some(format!("{}. {}", stage.heading(), stage.line())),
            Self::Approval { stage, .. } => Some(stage.line().to_owned()),
            _ => None,
        }
    }

    /// The first button. With none, as while the app connects again, the page
    /// has no other either.
    pub fn button(&self) -> Option<Button> {
        match self {
            Self::Installed | Self::Restarted => Some(Button::OpenAgain),
            Self::Approval { stage, .. } => stage.button(),
            Self::Untrusted { .. } | Self::Unchecked { .. } => Some(Button::CheckAgain),
        }
    }
}

/// Which file a path names, so that a file put in its place later is noticed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileIdentity {
    pub device: u64,
    /// The file's number on that device.
    pub file: u64,
    pub size: u64,
    /// When it was last modified, in seconds and nanoseconds since 1970.
    pub modified: (i64, i64),
}

impl FileIdentity {
    /// The identity of the file at `path` now, or `None` when it can't be
    /// read. Windows always answers `None`: Rust's standard library gives no
    /// file number there, and only macOS has a command that needs one.
    #[cfg(unix)]
    pub fn of(path: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt as _;

        let file = std::fs::metadata(path).ok()?;
        Some(Self {
            device: file.dev(),
            file: file.ino(),
            size: file.size(),
            modified: (file.mtime(), file.mtime_nsec()),
        })
    }

    #[cfg(not(unix))]
    pub fn of(_path: &Path) -> Option<Self> {
        None
    }
}

/// The program this process runs, as it was when the app started.
///
/// The command on the page trusts whatever build is at that path when it runs.
/// A build that replaced this one since would be trusted in its place, so the
/// command is given only while the file is still the one this process started
/// from. That is a hint and no proof: Subconscious checks the build itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunningProgram {
    path: PathBuf,
    at_startup: FileIdentity,
}

impl RunningProgram {
    /// Call once, as early as the app can, before anything has had time to
    /// replace the program. The path comes from the system with every link
    /// resolved, never from a setting, an argument or the environment.
    pub fn remember() -> Option<Self> {
        let path = std::env::current_exe().ok()?.canonicalize().ok()?;
        Self::remember_as(path, FileIdentity::of)
    }

    /// [`Self::remember`] with the path and the look at its file passed in,
    /// for tests.
    pub fn remember_as(
        path: PathBuf,
        look: impl FnOnce(&Path) -> Option<FileIdentity>,
    ) -> Option<Self> {
        let at_startup = look(&path)?;
        Some(Self { path, at_startup })
    }

    /// The command that trusts this build, or `None` when there is none to
    /// give safely: the program was replaced, isn't directly in an app
    /// bundle's `Contents/MacOS`, or its bundle's path isn't safe to quote.
    /// It looks at the file each time, so a caller asks again when the person
    /// copies the command, and never asks while drawing.
    pub fn trust_command(&self) -> Option<String> {
        self.trust_command_by(FileIdentity::of)
    }

    /// [`Self::trust_command`] with the look at the file passed in, for tests.
    pub fn trust_command_by(
        &self,
        look: impl FnOnce(&Path) -> Option<FileIdentity>,
    ) -> Option<String> {
        self.bundle_by(look)
            .map(|bundle| format!("ck app trust \"{bundle}\""))
    }

    /// The app bundle this program runs from, under the conditions of
    /// [`Self::trust_command`].
    fn bundle_by(&self, look: impl FnOnce(&Path) -> Option<FileIdentity>) -> Option<&str> {
        if look(&self.path)? != self.at_startup {
            return None;
        }
        bundle_of(&self.path)?
            .to_str()
            .filter(|bundle| bundle.chars().all(safe_in_double_quotes))
    }
}

/// The `.app` folder `program` belongs to, if it is directly in that folder's
/// `Contents/MacOS`.
fn bundle_of(program: &Path) -> Option<&Path> {
    let programs = program.parent()?;
    let contents = programs.parent()?;
    let bundle = contents.parent()?;
    (programs.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && bundle.extension()? == "app")
        .then_some(bundle)
}

/// Whether a shell takes `ch` between double quotes as itself, and the person
/// can see that it is there. The rest would let a folder's name end the
/// quotes, run something, or make the command read as another one.
fn safe_in_double_quotes(ch: char) -> bool {
    !(ch.is_control()
        || matches!(ch, '"' | '\\' | '$' | '`' | '!')
        || matches!(
            CodePointMapData::<GeneralCategory>::new().get(ch),
            GeneralCategory::Format
                | GeneralCategory::LineSeparator
                | GeneralCategory::ParagraphSeparator
        ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use subc_control::{AppBuildEntry, AppTrustedReply, ConnectionDescribeReply};

    /// The process id named in the fixture samples.
    const PID: u32 = 4242;
    /// The hash in the untrusted fixture sample.
    const HASH: &str = "0123456789abcdef0123456789abcdef01234567";
    const READY: LaunchCheck<'static> = LaunchCheck::Reason("ready_release");
    const NEITHER: Description<'static> = Description::Described {
        operator_app: None,
        dev_build: None,
    };

    macro_rules! described {
        ($name:literal) => {
            serde_json::from_str::<ConnectionDescribeReply>(include_str!(concat!(
                "../../../../fixtures/app-trust-v1/connection-describe-",
                $name,
                ".json"
            )))
            .unwrap()
        };
    }

    fn of(reply: &ConnectionDescribeReply) -> Description<'_> {
        Description::Described {
            operator_app: reply.operator_app.as_ref(),
            dev_build: reply.dev_build.as_ref(),
        }
    }

    fn report<'a>(
        platform: Platform,
        description: Description<'a>,
        launch_check: LaunchCheck<'a>,
    ) -> Report<'a> {
        Report {
            description,
            launch_check,
            can_ask: false,
            pid: PID,
            platform,
        }
    }

    fn untrusted_build(cdhash: &str) -> ConnectionDevBuild {
        ConnectionDevBuild::Untrusted {
            cdhash: cdhash.into(),
        }
    }

    fn untrusted() -> Verdict {
        Verdict::Recovery(Recovery::Untrusted {
            cdhash: Cdhash::read(HASH).unwrap(),
            can_ask: false,
        })
    }

    fn unchecked(cdhash: Option<&str>) -> Verdict {
        Verdict::Recovery(Recovery::Unchecked {
            cdhash: cdhash.map(|text| Cdhash::read(text).unwrap()),
        })
    }

    #[test]
    fn each_report_gives_its_verdict_on_each_system() {
        use Verdict::Open;

        let recognised = described!("operator-app");
        let untrusted_reply = described!("untrusted");
        let ineligible = described!("ineligible");
        let unavailable = described!("unavailable");
        let unknown = described!("unknown-status");
        let neither = described!("neither");
        assert_eq!(of(&neither), NEITHER);
        // The fixture's launch check, with a reason the app has no rule for.
        let trusted: AppTrustedReply<AppBuildEntry> = serde_json::from_str(include_str!(
            "../../../../fixtures/app-trust-v1/app-trusted-launch-check-reply.json"
        ))
        .unwrap();
        let fixture_check = trusted.launch_check.unwrap();
        let fixture_reason = LaunchCheck::Reason(&fixture_check.reason);

        let app = recognised.operator_app.as_ref();
        let both = Description::Described {
            operator_app: app,
            dev_build: untrusted_reply.dev_build.as_ref(),
        };
        let both_ineligible = Description::Described {
            operator_app: app,
            dev_build: ineligible.dev_build.as_ref(),
        };
        let another_app = OperatorApp::new("another-app", PID);
        let another_process = OperatorApp::new(APP, PID + 1);
        let recognised_as = |app| Description::Described {
            operator_app: Some(app),
            dev_build: None,
        };

        let short = untrusted_build(&HASH[..39]);
        let long = untrusted_build(&format!("{HASH}0"));
        let not_hex = untrusted_build(&format!("{}g", &HASH[..39]));
        // Forty bytes, with a letter of two bytes across the sixteenth, where
        // the Build line would be cut.
        let multibyte = untrusted_build(&format!("{}é{}", &HASH[..15], &HASH[17..]));
        let ConnectionDevBuild::Untrusted { cdhash } = &multibyte else {
            unreachable!()
        };
        assert_eq!(cdhash.len(), 40);
        let reported = |build| Description::Described {
            operator_app: None,
            dev_build: Some(build),
        };

        use LaunchCheck::{Absent, Failed, NotAsked, Reason, Refused};
        let installed = || Verdict::Recovery(Recovery::Installed);
        // The verdict on macOS, then on Windows and Linux.
        let rows = [
            ("recognised", of(&recognised), NotAsked, Open, Open),
            (
                "untrusted",
                of(&untrusted_reply),
                NotAsked,
                untrusted(),
                Open,
            ),
            (
                "ineligible",
                of(&ineligible),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "unavailable",
                of(&unavailable),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "unknown status",
                of(&unknown),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "short hash",
                reported(&short),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "long hash",
                reported(&long),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "hash not hex",
                reported(&not_hex),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "multibyte hash",
                reported(&multibyte),
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "recognised and untrusted",
                both,
                NotAsked,
                unchecked(Some(HASH)),
                Open,
            ),
            (
                "recognised and ineligible",
                both_ineligible,
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "unreadable",
                Description::Unreadable,
                NotAsked,
                unchecked(None),
                Open,
            ),
            (
                "unreadable, ready",
                Description::Unreadable,
                READY,
                unchecked(None),
                Open,
            ),
            (
                "neither, ready test build",
                NEITHER,
                Reason("ready_test_build"),
                Open,
                installed(),
            ),
            (
                "neither, ready release",
                NEITHER,
                Reason("ready_release"),
                Open,
                installed(),
            ),
            (
                "development build, ready",
                of(&untrusted_reply),
                READY,
                untrusted(),
                Open,
            ),
            ("recognised, ready", of(&recognised), READY, Open, Open),
            (
                "another app, ready",
                recognised_as(&another_app),
                READY,
                Open,
                Open,
            ),
            (
                "another process, ready",
                recognised_as(&another_process),
                READY,
                Open,
                Open,
            ),
            (
                "no such check, ready",
                Description::NoSuchCheck,
                READY,
                Open,
                Open,
            ),
            ("refused, ready", Description::Refused, READY, Open, Open),
            (
                "neither, fixture reason",
                NEITHER,
                fixture_reason,
                Open,
                Open,
            ),
            (
                "neither, already running",
                NEITHER,
                Reason("already_running"),
                Open,
                Open,
            ),
            (
                "neither, unknown reason",
                NEITHER,
                Reason("ready_future"),
                Open,
                Open,
            ),
            ("neither, empty reason", NEITHER, Reason(""), Open, Open),
            ("neither, no launch check", NEITHER, Absent, Open, Open),
            (
                "neither, launch check refused",
                NEITHER,
                Refused,
                Open,
                Open,
            ),
            ("neither, launch check failed", NEITHER, Failed, Open, Open),
        ];
        for (name, description, launch_check, mac, elsewhere) in rows {
            for (platform, expected) in [
                (Platform::MacOs, mac),
                (Platform::WindowsOrLinux, elsewhere),
            ] {
                assert_eq!(
                    report(platform, description, launch_check).verdict(),
                    expected,
                    "{name} on {platform:?}"
                );
            }
        }
    }

    #[test]
    fn no_check_nothing_named_a_refusal_and_no_end_each_open_the_workspace() {
        for platform in [Platform::MacOs, Platform::WindowsOrLinux] {
            for (description, name) in [
                (Description::NoSuchCheck, "no such check"),
                (NEITHER, "not recognised"),
                (Description::Refused, "the check was refused"),
                (
                    Description::Unfinished,
                    "its check of this copy didn’t finish",
                ),
            ] {
                let report = report(platform, description, LaunchCheck::NotAsked);
                assert_eq!(report.verdict(), Verdict::Open);
                assert_eq!(report.opened_unrecognised(), Some(name));
            }
        }
    }

    /// Subconscious says the app is already running to a copy it opened
    /// itself, so that copy never offers to open the app once more.
    #[test]
    fn a_reopened_copy_still_not_recognised_opens_the_workspace() {
        let report = report(
            Platform::WindowsOrLinux,
            NEITHER,
            LaunchCheck::Reason("already_running"),
        );
        assert_eq!(report.verdict(), Verdict::Open);
        assert_eq!(
            report.opened_unrecognised(),
            Some("not recognised, launch check already_running")
        );
    }

    #[test]
    fn only_a_forgotten_copy_that_cant_be_opened_again_is_turned_away() {
        let elsewhere = Platform::WindowsOrLinux;
        let says =
            |platform, description, check| report(platform, description, check).turned_away();
        for reason in [
            "index_missing",
            "not_trusted",
            "a reason of a later version",
        ] {
            assert!(says(elsewhere, NEITHER, LaunchCheck::Reason(reason)));
            assert!(!says(Platform::MacOs, NEITHER, LaunchCheck::Reason(reason)));
            assert!(!says(
                elsewhere,
                Description::NoSuchCheck,
                LaunchCheck::Reason(reason)
            ));
        }
        for check in [
            LaunchCheck::Reason("ready_release"),
            LaunchCheck::Reason("ready_test_build"),
            LaunchCheck::Absent,
            LaunchCheck::Failed,
        ] {
            assert!(!says(elsewhere, NEITHER, check));
        }
    }

    #[test]
    fn a_copy_the_launcher_started_directly_opens_the_workspace() {
        for (reason, name) in [
            ("not_trusted", "not recognised, launch check not_trusted"),
            (
                "app_not_installed",
                "not recognised, launch check app_not_installed",
            ),
        ] {
            let report = report(
                Platform::WindowsOrLinux,
                NEITHER,
                LaunchCheck::Reason(reason),
            );
            assert_eq!(report.verdict(), Verdict::Open);
            assert_eq!(report.opened_unrecognised(), Some(name));
        }
    }

    /// Why an unreadable answer is a case of its own: a report with a part
    /// missing never arrives as a development build.
    #[test]
    fn a_development_build_with_a_part_missing_spoils_the_whole_answer() {
        for build in [r#"{"status":"untrusted"}"#, "{}", r#""untrusted""#] {
            let answer =
                format!(r#"{{"op":"connection.describe","local":true,"dev_build":{build}}}"#);
            assert!(
                serde_json::from_str::<ConnectionDescribeReply>(&answer).is_err(),
                "{build}"
            );
        }
    }

    #[test]
    fn only_a_description_naming_nothing_leads_to_the_launch_check() {
        let recognised = described!("operator-app");
        let untrusted = described!("untrusted");
        let others = [
            Description::NoSuchCheck,
            Description::Refused,
            Description::Unreadable,
            Description::Unfinished,
            of(&recognised),
            of(&untrusted),
        ];
        assert!(NEITHER.leads_to_launch_check(Platform::WindowsOrLinux));
        assert!(!NEITHER.leads_to_launch_check(Platform::MacOs));
        for description in others {
            assert!(!description.leads_to_launch_check(Platform::WindowsOrLinux));
        }
    }

    #[test]
    fn the_log_names_what_was_reported_and_only_for_an_unrecognised_copy() {
        let recognised = described!("operator-app");
        let untrusted_reply = described!("untrusted");
        let ineligible = described!("ineligible");
        let unavailable = described!("unavailable");
        let unknown = described!("unknown-status");
        let another_app = OperatorApp::new("another-app", PID);
        let another_process = OperatorApp::new(APP, PID + 1);
        let recognised_as = |app| Description::Described {
            operator_app: Some(app),
            dev_build: None,
        };
        let both = Description::Described {
            operator_app: recognised.operator_app.as_ref(),
            dev_build: untrusted_reply.dev_build.as_ref(),
        };
        use LaunchCheck::{Absent, Failed, NotAsked, Reason, Refused};
        for (description, launch_check, expected) in [
            (of(&recognised), NotAsked, None),
            (NEITHER, READY, None),
            (
                Description::Unreadable,
                NotAsked,
                Some("the answer was unreadable"),
            ),
            (
                recognised_as(&another_app),
                NotAsked,
                Some("recognised as another app"),
            ),
            (
                recognised_as(&another_process),
                NotAsked,
                Some("recognised as another process"),
            ),
            (
                both,
                NotAsked,
                Some("recognised and also reported as a development build"),
            ),
            (
                of(&untrusted_reply),
                NotAsked,
                Some("an untrusted development build"),
            ),
            (
                of(&ineligible),
                NotAsked,
                Some("an ineligible development build"),
            ),
            (
                of(&unavailable),
                NotAsked,
                Some("a development build that could not be checked"),
            ),
            (
                of(&unknown),
                NotAsked,
                Some("a development build with an unknown status"),
            ),
            (NEITHER, Absent, Some("not recognised, no launch check")),
            (
                NEITHER,
                Refused,
                Some("not recognised, launch check refused"),
            ),
            (NEITHER, Failed, Some("not recognised, launch check failed")),
            (
                NEITHER,
                Reason("a reason this app has never heard of"),
                Some("not recognised, launch check with another reason"),
            ),
        ] {
            assert_eq!(
                report(Platform::WindowsOrLinux, description, launch_check).opened_unrecognised(),
                expected
            );
        }
        for reason in [
            "app_unknown",
            "index_missing",
            "digest_mismatch",
            "digest_changed",
            "below_floor",
            "install_unreadable",
        ] {
            assert_eq!(
                report(Platform::WindowsOrLinux, NEITHER, Reason(reason))
                    .opened_unrecognised()
                    .unwrap(),
                format!("not recognised, launch check {reason}")
            );
        }
        // On macOS the page shows for this one, so there is nothing to log.
        assert_eq!(
            report(Platform::MacOs, of(&untrusted_reply), NotAsked).opened_unrecognised(),
            None
        );
    }

    #[test]
    fn opening_the_installed_copy_names_it_and_the_button() {
        assert_eq!(
            Operation::open_installed(),
            Operation {
                kind: "app.open",
                target: "alfonso-desktop".into(),
                choice: "Open Alfonso again".into(),
            }
        );
    }

    #[tokio::test(start_paused = true)]
    async fn reopening_allows_time_to_place_an_update_or_confirm_a_test_build() {
        let limits = Limits::AFTER_THE_QUIT;
        for seconds in [12, 60, 290] {
            let answer = limits
                .opening(async {
                    tokio::time::sleep(Duration::from_secs(seconds)).await;
                    "launched"
                })
                .await;
            assert!(matches!(answer, Ok("launched")), "{seconds}s: {answer:?}");
        }
        let started = tokio::time::Instant::now();
        let answer = limits.opening(std::future::pending::<()>()).await;
        assert!(matches!(answer, Err(NotOpened::NoAnswerInTime)));
        assert_eq!(started.elapsed(), Duration::from_secs(300));
    }

    #[tokio::test(start_paused = true)]
    async fn a_connection_that_never_completes_is_given_up_after_five_seconds() {
        let started = tokio::time::Instant::now();
        let answer = open_installed(std::future::pending(), Limits::AFTER_THE_QUIT).await;
        assert!(
            matches!(answer, Err(NotOpened::NoConnectionInTime)),
            "{answer:?}"
        );
        assert_eq!(started.elapsed(), Duration::from_secs(5));
    }

    /// Every sentence whose words don't depend on the client's own errors.
    /// The tests of the app's last step have the others, from the real client.
    #[test]
    fn what_is_told_claims_only_what_is_certain() {
        const CLOSED: &str = "Alfonso closed but couldn’t open again. Open it from your apps.";
        let refused = |code: &str| {
            NotOpened::Failed(AppOpenError::Refused {
                code: code.into(),
                message: "the index is newer".into(),
            })
        };
        let cause = || Box::new(std::io::Error::other("the connection closed"));
        let call = |error| NotOpened::Failed(AppOpenError::Call(error));
        for (outcome, sentence) in [
            (
                refused("app_verification_failed"),
                "Alfonso wasn’t opened: CortexKit couldn’t confirm that the installed copy is \
                 genuine (the index is newer). Install Alfonso again.",
            ),
            (refused("app_not_installed"), CLOSED),
            (refused("app_updating"), CLOSED),
            (refused("a code of a later version"), CLOSED),
            (
                NotOpened::NotStarted(std::io::Error::other("no threads left")),
                CLOSED,
            ),
            (NotOpened::NoConnectionInTime, CLOSED),
            (call(CallError::NotSent(cause())), CLOSED),
            (
                call(CallError::OutcomeUnknown(cause())),
                "Alfonso may already be opening: CortexKit didn’t answer (request outcome \
                 unknown: the connection closed). If it doesn’t appear, open it again.",
            ),
            (
                NotOpened::NoAnswerInTime,
                "Alfonso may already be opening: CortexKit didn’t answer. If it doesn’t \
                 appear, open it again.",
            ),
        ] {
            assert_eq!(outcome.sentence(), sentence, "{outcome:?}");
        }
    }

    #[test]
    fn process_id_zero_recognises_nothing() {
        let app = OperatorApp::new(APP, 0);
        let report = Report {
            description: Description::Described {
                operator_app: Some(&app),
                dev_build: None,
            },
            launch_check: LaunchCheck::NotAsked,
            can_ask: false,
            pid: 0,
            platform: Platform::MacOs,
        };
        assert_eq!(report.verdict(), Verdict::Open);
        assert_eq!(
            report.opened_unrecognised(),
            Some("recognised without a process id")
        );
    }

    fn recovery(verdict: Verdict) -> Recovery {
        match verdict {
            Verdict::Recovery(recovery) => recovery,
            Verdict::Open => panic!("the workspace opened"),
        }
    }

    fn assert_unchecked_words(page: &Page, build: Option<&str>) {
        assert_eq!(page.heading(), "Alfonso couldn’t check this build");
        assert_eq!(
            page.line(),
            "Check again to see if this copy can connect to CortexKit."
        );
        assert_eq!(page.command(), None);
        assert_eq!(page.build(), build);
        assert_eq!(page.button().unwrap().label(), "Check again");
    }

    #[test]
    fn an_untrusted_build_shows_its_command_or_the_neutral_words() {
        let command = "ck app trust \"/Users/ada/Applications/Alfonso.app\"";
        let page = recovery(untrusted()).page(Some(command.into()), &Approval::default(), false);
        assert_eq!(page.heading(), "This build of Alfonso isn’t trusted yet");
        assert_eq!(
            page.line(),
            "Alfonso can’t request approval here. Run this command in a terminal on this computer, then check again."
        );
        assert_eq!(page.command(), Some(command));
        assert_eq!(page.build(), Some("Build 0123456789abcdef"));
        assert_eq!(page.button().unwrap().label(), "Check again");

        assert_unchecked_words(
            &recovery(untrusted()).page(None, &Approval::default(), false),
            Some("Build 0123456789abcdef"),
        );
    }

    #[test]
    fn the_installed_copy_is_offered_with_its_own_button() {
        // A command never belongs to this state, even if one is at hand.
        for command in [None, Some("ck app trust \"/Alfonso.app\"".to_owned())] {
            let page = Recovery::Installed.page(command, &Approval::default(), false);
            assert_eq!(page.heading(), "Open Alfonso from its launcher");
            assert_eq!(
                page.line(),
                "CortexKit can verify the installed copy of Alfonso. Open that copy to continue."
            );
            assert_eq!(page.command(), None);
            assert_eq!(page.build(), None);
            assert_eq!(page.button().unwrap().label(), "Open Alfonso again");
        }
    }

    #[test]
    fn a_previously_recognised_copy_explains_the_restart() {
        let page = Recovery::Installed.page(None, &Approval::default(), true);
        assert_eq!(page.heading(), "CortexKit was restarted");
        assert_eq!(
            page.line(),
            "Open Alfonso again to go on. Your windows and unsent text come back."
        );
        assert_eq!(page.button(), Some(Button::OpenAgain));
    }

    #[test]
    fn a_build_line_shows_only_for_a_whole_hash_and_never_brings_a_command() {
        let recognised = described!("operator-app");
        let untrusted_reply = described!("untrusted");
        let both = Description::Described {
            operator_app: recognised.operator_app.as_ref(),
            dev_build: untrusted_reply.dev_build.as_ref(),
        };
        let command = || Some("ck app trust \"/Alfonso.app\"".to_owned());
        let shown =
            |description| {
                recovery(report(Platform::MacOs, description, LaunchCheck::NotAsked).verdict())
                    .page(command(), &Approval::default(), false)
            };
        assert_unchecked_words(&shown(both), Some("Build 0123456789abcdef"));

        let malformed = untrusted_build("0123456789abcdef");
        assert_unchecked_words(
            &shown(Description::Described {
                operator_app: None,
                dev_build: Some(&malformed),
            }),
            None,
        );
        assert_unchecked_words(&shown(Description::Unreadable), None);
    }

    const AT_STARTUP: FileIdentity = FileIdentity {
        device: 1,
        file: 2,
        size: 3,
        modified: (4, 5),
    };

    /// The command for a program at `path` that nobody has touched since.
    fn command_for(path: impl Into<PathBuf>) -> Option<String> {
        let path = path.into();
        RunningProgram::remember_as(path.clone(), |_| Some(AT_STARTUP))
            .unwrap()
            .trust_command_by(|looked| {
                assert_eq!(looked, path);
                Some(AT_STARTUP)
            })
    }

    /// No command, so an untrusted build gets the neutral words.
    fn assert_no_command(path: impl Into<PathBuf>, why: &str) {
        let command = command_for(path);
        assert_eq!(command, None, "{why}");
        assert_unchecked_words(
            &recovery(untrusted()).page(command, &Approval::default(), false),
            Some("Build 0123456789abcdef"),
        );
    }

    #[test]
    fn the_command_quotes_the_bundles_path() {
        for bundle in [
            "/Applications/Alfonso.app",
            "/Users/ada/My Apps/Alfonso Desktop.app",
            "/Users/ada/Ada's Mac/Alfonso.app",
            "/Users/ada/Développement/アプリ/Alfonso.app",
        ] {
            assert_eq!(
                command_for(format!("{bundle}/Contents/MacOS/alfonso-desktop")),
                Some(format!("ck app trust \"{bundle}\""))
            );
        }
    }

    #[test]
    fn a_path_a_shell_or_a_reader_could_mistake_gives_no_command() {
        let read_by_a_shell = ['"', '\\', '$', '`', '!'];
        let controls = ['\n', '\t', '\u{7f}', '\u{85}'];
        // A soft hyphen, a zero width space, a right-to-left mark, override
        // and isolate, a byte order mark, and the line and paragraph
        // separators.
        let unseen = [
            '\u{ad}', '\u{200b}', '\u{200f}', '\u{202e}', '\u{2067}', '\u{feff}', '\u{2028}',
            '\u{2029}',
        ];
        for ch in read_by_a_shell.into_iter().chain(controls).chain(unseen) {
            let why = format!("U+{:04X}", u32::from(ch));
            assert_no_command(
                format!("/Users/ada/a{ch}b/Alfonso.app/Contents/MacOS/alfonso-desktop"),
                &why,
            );
            assert_no_command(
                format!("/Users/ada/a{ch}.app/Contents/MacOS/alfonso-desktop"),
                &why,
            );
        }
    }

    #[test]
    fn a_path_that_is_not_text_gives_no_command() {
        #[cfg(unix)]
        let folder = {
            use std::os::unix::ffi::OsStringExt as _;
            std::ffi::OsString::from_vec(b"/Users/ada/\xff".to_vec())
        };
        #[cfg(windows)]
        let folder = {
            use std::os::windows::ffi::OsStringExt as _;
            std::ffi::OsString::from_wide(&[0x2f, 0xd800])
        };
        let path = PathBuf::from(folder).join("Alfonso.app/Contents/MacOS/alfonso-desktop");
        assert!(path.to_str().is_none());
        assert_no_command(path, "not UTF-8");
    }

    #[test]
    fn a_program_not_directly_in_its_bundle_gives_no_command() {
        for path in [
            "/usr/local/bin/alfonso-desktop",
            "/build/target/debug/alfonso-desktop",
            "/Applications/Alfonso.app/alfonso-desktop",
            "/Applications/Alfonso.app/Contents/alfonso-desktop",
            "/Applications/Alfonso.app/Contents/Helpers/alfonso-desktop",
            "/Applications/Alfonso.app/Contents/MacOS/bin/alfonso-desktop",
            "/Applications/Alfonso.app/Other/MacOS/alfonso-desktop",
            "/Applications/Alfonso/Contents/MacOS/alfonso-desktop",
            "/Applications/.app/Contents/MacOS/alfonso-desktop",
            "/Contents/MacOS/alfonso-desktop",
            "alfonso-desktop",
        ] {
            assert_no_command(path, path);
        }
    }

    #[test]
    fn a_program_replaced_since_startup_gives_no_command() {
        let program = RunningProgram::remember_as(
            "/Applications/Alfonso.app/Contents/MacOS/alfonso-desktop".into(),
            |_| Some(AT_STARTUP),
        )
        .unwrap();
        assert!(program.trust_command_by(|_| Some(AT_STARTUP)).is_some());
        for (what, now) in [
            (
                "device",
                Some(FileIdentity {
                    device: 9,
                    ..AT_STARTUP
                }),
            ),
            (
                "file number",
                Some(FileIdentity {
                    file: 9,
                    ..AT_STARTUP
                }),
            ),
            (
                "size",
                Some(FileIdentity {
                    size: 9,
                    ..AT_STARTUP
                }),
            ),
            (
                "modification second",
                Some(FileIdentity {
                    modified: (9, 5),
                    ..AT_STARTUP
                }),
            ),
            (
                "modification nanosecond",
                Some(FileIdentity {
                    modified: (4, 9),
                    ..AT_STARTUP
                }),
            ),
            ("file gone", None),
        ] {
            let command = program.trust_command_by(|_| now);
            assert_eq!(command, None, "{what}");
            assert_unchecked_words(
                &recovery(untrusted()).page(command, &Approval::default(), false),
                Some("Build 0123456789abcdef"),
            );
        }
    }

    /// The look the app itself uses, on real files.
    #[cfg(unix)]
    #[test]
    fn a_files_identity_follows_the_file_and_not_its_name() {
        let running = RunningProgram::remember().expect("this test program");
        assert!(running.path.is_absolute());
        assert_eq!(FileIdentity::of(&running.path), Some(running.at_startup));

        let folder =
            std::env::temp_dir().join(format!("alfonso-recognition-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = folder.join("program");
        std::fs::write(&program, "first").unwrap();
        let first = FileIdentity::of(&program).unwrap();
        assert_eq!(first.size, 5);
        assert_eq!(FileIdentity::of(&program), Some(first));

        // Another file of the same size put in its place, as an update does.
        let update = folder.join("update");
        std::fs::write(&update, "other").unwrap();
        std::fs::rename(&update, &program).unwrap();
        let second = FileIdentity::of(&program).unwrap();
        assert_eq!(second.size, first.size);
        assert_ne!(second, first);

        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(FileIdentity::of(&program), None);
    }
}
