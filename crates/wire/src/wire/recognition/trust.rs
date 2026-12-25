//! Asking Subconscious to trust the running macOS development build, and what
//! the page says while the person decides and after.
//!
//! Whoever approves lets this very program read chats and answer approvals.
//! So a request names the build's code hash as well as its place, and it is
//! offered only to a Subconscious that compares the two before it asks the
//! person ([`AppTrustConnection::offers_app_trust`]). A [`TrustRequest`] can be
//! made only from the hash on the page and a fresh look at the running program,
//! and it can't be copied: one press makes one, and [`ask`] uses it up.
//!
//! No answer opens the workspace. That takes a new connection, which goes
//! through the same check as the first.

use std::path::Path;

use subc_client_rs::{AppTrustConnection, AppTrustError, SubcConsumer};
use subc_control::{AppBuildEntry, ConnectionDevBuild};
use subc_protocol::ErrorBody;

use super::{Cdhash, FileIdentity, RunningProgram};
use crate::gate::Operation;
use crate::wire::Link;
use crate::wire::recognition::Recovery;

/// Subconscious's name for the request.
const TRUST: &str = "app.trust";

/// One request to trust the running build.
#[derive(Debug, PartialEq, Eq)]
pub struct TrustRequest {
    path: String,
    cdhash: Cdhash,
}

impl TrustRequest {
    /// The app bundle, as an absolute path.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// The build the person was shown.
    pub fn cdhash(&self) -> &Cdhash {
        &self.cdhash
    }
}

impl RunningProgram {
    /// The request to trust this build as the one with `cdhash`, or `None`
    /// wherever [`Self::trust_command_by`] gives no command.
    pub fn trust_request_by(
        &self,
        cdhash: &Cdhash,
        look: impl FnOnce(&Path) -> Option<FileIdentity>,
    ) -> Option<TrustRequest> {
        Some(TrustRequest {
            path: self.bundle_by(look)?.to_owned(),
            cdhash: cdhash.clone(),
        })
    }
}

impl Operation {
    /// Trust the build with the request's hash, at its path.
    pub fn trust_build(request: &TrustRequest) -> Self {
        Self {
            kind: TRUST,
            target: request.path.clone(),
            choice: request.cdhash.0.clone(),
        }
    }
}

/// Asks Subconscious to trust the build `request` names, over the connection
/// that reported it.
///
/// The client sends over `reported` alone and at most once, waits longer than
/// Subconscious itself does for the person, and withdraws the question if this
/// is dropped. But it takes the hash it sends from `reported` and can't know
/// which one the person was shown, so the two are compared here.
pub async fn ask(
    consumer: &SubcConsumer,
    reported: &AppTrustConnection,
    request: TrustRequest,
) -> Answer {
    if !names(reported.facts().dev_build(), &request.cdhash) {
        return Answer::NotSent("the connection reported another build".into());
    }
    Answer::of(consumer.app_trust(reported, &request.path).await)
}

/// Whether `build` is the untrusted one with the hash `shown`.
fn names(build: Option<&ConnectionDevBuild>, shown: &Cdhash) -> bool {
    matches!(build, Some(ConnectionDevBuild::Untrusted { cdhash }) if *cdhash == shown.0)
}

/// What came of the one request.
#[derive(Clone, Debug)]
pub enum Answer {
    /// The build Subconscious trusts now, or trusted already.
    Entry(AppBuildEntry),
    Refused(ErrorBody),
    /// Subconscious may have the request, and may even have trusted the
    /// build: no answer came, or none that can be read. With the reason, for
    /// the log.
    Lost(String),
    /// The request never left this app. With the reason, for the log.
    NotSent(String),
}

/// How the person's attempt ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Subconscious trusts the build the request named.
    Trusted,
    /// Another build lies at the path by now.
    Replaced,
    /// The person said no.
    Declined,
    TookTooLong,
    /// The computer couldn't confirm that it is the person.
    CannotConfirm,
    /// Another approval was in front of this one.
    Busy,
    CannotApprove,
    /// Nobody knows whether the build is trusted now.
    Unanswered,
    NotSent,
}

impl Answer {
    /// Only what is certain to have stayed in this app counts as not sent.
    fn of(result: Result<AppBuildEntry, AppTrustError>) -> Self {
        match result {
            Ok(entry) => Self::Entry(entry),
            Err(AppTrustError::Refused {
                code,
                message,
                detail,
            }) => {
                let mut refusal = ErrorBody::new(code, message);
                refusal.detail = detail;
                Self::Refused(refusal)
            }
            Err(error @ AppTrustError::Unsupported) => Self::NotSent(error.to_string()),
            Err(AppTrustError::Call(error)) if error.never_forwarded() == Some(true) => {
                Self::NotSent(error.to_string())
            }
            Err(error) => Self::Lost(error.to_string()),
        }
    }

    /// What this answer to a request for the build `asked` comes to. Codes and
    /// reasons can be added at any time, so an unknown one has its place too.
    pub fn outcome(&self, asked: &Cdhash) -> Outcome {
        match self {
            Self::Entry(AppBuildEntry::CodeDirectory(build))
                if build.cdhash.eq_ignore_ascii_case(&asked.0) =>
            {
                Outcome::Trusted
            }
            Self::Entry(_) | Self::Lost(_) => Outcome::Unanswered,
            Self::NotSent(_) => Outcome::NotSent,
            Self::Refused(error) => match (error.code.as_str(), reason(error)) {
                ("build_changed", _) => Outcome::Replaced,
                ("operator_declined", Some("person")) => Outcome::Declined,
                ("operator_presence_unavailable", Some("timeout")) => Outcome::TookTooLong,
                // It waited behind another approval until its time was over.
                ("operator_presence_unavailable", Some("queue_wait")) | ("app_trust_busy", _) => {
                    Outcome::Busy
                }
                ("operator_declined" | "operator_presence_unavailable", _) => {
                    Outcome::CannotConfirm
                }
                _ => Outcome::CannotApprove,
            },
        }
    }

    /// What the log says of this answer. The page shows none of it.
    pub fn for_log(&self, asked: &Cdhash) -> String {
        match self {
            Self::Entry(_) if self.outcome(asked) == Outcome::Trusted => {
                "Subconscious trusts this build".into()
            }
            Self::Entry(_) => "Subconscious answered about another build".into(),
            // Quoted, so that nothing in them can start a line of its own.
            Self::Refused(error) => format!(
                "Subconscious refused to trust this build: {:?}, reason {:?}: {:?}",
                error.code,
                reason(error).unwrap_or("none"),
                error.message
            ),
            Self::Lost(why) => format!("no answer about trusting this build: {why:?}"),
            Self::NotSent(why) => format!("nothing asked for trust in this build: {why:?}"),
        }
    }
}

fn reason(error: &ErrorBody) -> Option<&str> {
    error.detail.as_ref()?.get("reason")?.as_str()
}

/// What the page is about, once trust in the build can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    /// The person can ask.
    Offer,
    /// The request is out, and the person decides in the system's window.
    Waiting,
    /// Subconscious trusts the build, and the new connection is being made.
    Trusted,
    Replaced,
    TookTooLong,
    CannotConfirm,
    Busy,
    CannotApprove,
    Unanswered,
}

impl Stage {
    pub(super) fn heading(self) -> &'static str {
        match self {
            Self::Trusted => "This build is trusted",
            Self::Replaced => "Alfonso was replaced",
            Self::Unanswered => "Alfonso couldn’t check this build",
            _ => "This build of Alfonso isn’t trusted yet",
        }
    }

    pub(super) fn line(self) -> &'static str {
        match self {
            Self::Offer => {
                "Approve this development build on this computer to open Alfonso. Each new build needs approval once."
            }
            Self::Waiting => {
                "Complete the approval in the system window. It may be behind this window."
            }
            Self::Trusted => "Connecting again…",
            Self::Replaced => {
                "Another build took this one’s place while it was open. Quit Alfonso and open it again."
            }
            Self::TookTooLong => "The approval took too long. Try again.",
            Self::CannotConfirm => {
                "This computer can’t confirm it’s you right now. Try again, or run the command below."
            }
            Self::Busy => "Another approval is open on this computer. Finish it, then try again.",
            Self::CannotApprove => "This build can’t be approved from here.",
            Self::Unanswered => {
                "The answer didn’t arrive. Check again to see if this build is trusted."
            }
        }
    }

    /// Whether the command for a terminal helps here.
    pub(super) fn shows_command(self) -> bool {
        matches!(self, Self::CannotConfirm | Self::CannotApprove)
    }

    /// Whether the person can press for a request from here.
    fn asks(self) -> bool {
        matches!(
            self,
            Self::Offer | Self::TookTooLong | Self::CannotConfirm | Self::Busy
        )
    }

    pub(super) fn button(self) -> Option<super::Button> {
        use super::Button;
        match self {
            Self::Waiting => Some(Button::Waiting),
            Self::Trusted => None,
            _ if self.asks() => Some(Button::Trust),
            _ => Some(Button::CheckAgain),
        }
    }
}

/// The one attempt to have this build trusted, for all windows, and how the
/// last one ended. It only remembers: nothing here sends, or sends again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Approval {
    /// None while there was no attempt whose end still matters.
    stage: Option<Stage>,
    /// The person pressed Check again since the attempt ended.
    checks_again: bool,
    changes: u64,
}

impl Approval {
    /// A press was let through, and its request goes out. False, with nothing
    /// changed, while another is out, and once another build has taken this
    /// one's place.
    pub fn begin(&mut self) -> bool {
        if matches!(self.stage, Some(Stage::Waiting | Stage::Replaced)) {
            return false;
        }
        self.put(Some(Stage::Waiting));
        true
    }

    /// The attempt under way ended. Returns whether one was.
    pub fn ended(&mut self, outcome: Outcome) -> bool {
        if !self.is_waiting() {
            return false;
        }
        self.put(match outcome {
            Outcome::Trusted => Some(Stage::Trusted),
            Outcome::Replaced => Some(Stage::Replaced),
            Outcome::TookTooLong => Some(Stage::TookTooLong),
            Outcome::CannotConfirm => Some(Stage::CannotConfirm),
            Outcome::Busy => Some(Stage::Busy),
            Outcome::CannotApprove => Some(Stage::CannotApprove),
            Outcome::Unanswered => Some(Stage::Unanswered),
            Outcome::Declined | Outcome::NotSent => None,
        });
        true
    }

    /// The person's own Check again started a new check.
    pub fn check_again(&mut self) {
        self.checks_again = true;
    }

    /// A check of a new connection ended with `link`. Returns whether that
    /// changes the page. An attempt nobody heard the end of is over only once
    /// the person has checked again, since the system's window may still be
    /// open; a build that was replaced stays so for as long as this copy runs.
    pub fn checked(&mut self, link: &Link) -> bool {
        let still_untrusted = matches!(link, Link::Recovery(Recovery::Untrusted { .. }));
        let over = match self.stage {
            None | Some(Stage::Offer | Stage::Waiting | Stage::Replaced) => false,
            Some(Stage::Trusted) => true,
            Some(Stage::Unanswered) => self.checks_again || link.is_connected(),
            Some(_) => self.checks_again || !still_untrusted,
        };
        if over {
            self.put(None);
        }
        over
    }

    /// Whether a request is out.
    pub fn is_waiting(&self) -> bool {
        self.stage == Some(Stage::Waiting)
    }

    /// Goes up each time the page has something else to say, so a press or a
    /// spoken sentence can be told to belong to an earlier page.
    pub fn changes(&self) -> u64 {
        self.changes
    }

    fn put(&mut self, stage: Option<Stage>) {
        self.stage = stage;
        self.checks_again = false;
        self.changes += 1;
    }

    /// The stage the page shows for an untrusted build, or `None` for the page
    /// with the command alone. `can_ask` is whether trust can be asked for over
    /// the connection the page speaks about, and `has_command` whether the
    /// program is still the one this copy started from, at a path that can be
    /// named.
    pub(super) fn stage(&self, can_ask: bool, has_command: bool) -> Option<Stage> {
        match self.stage {
            // These say what happened, whatever can be asked for now.
            Some(
                stage @ (Stage::Waiting
                | Stage::Trusted
                | Stage::Replaced
                | Stage::Unanswered
                | Stage::CannotApprove),
            ) => Some(stage),
            stage => (can_ask && has_command).then(|| stage.unwrap_or(Stage::Offer)),
        }
    }
}

#[cfg(test)]
mod tests;
