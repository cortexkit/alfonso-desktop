//! The exact reviewed command and its display-only representation.

use serde::Deserialize;
use serde_json::Value;

use super::{
    AnswerDelivery, AnswerRequest, Card, Op, Write, call_options, list_features,
    served_time::{self, Reading},
};
pub use crate::code_text::{CodeLine, Mark, Token};

pub const KIND: &str = "sandbox_escape";
pub const FEATURE: &str = "sandbox-escape-approval";
/// Declared with the reads, it asks Cingulate to serve the third answer,
/// "Always allow these programs for this project", and the programs it
/// allows. A Cingulate that doesn't know the feature serves the card with
/// its two answers, as before.
pub const ALWAYS_FEATURE: &str = "sandbox-escape-always";
/// What the third answer allows besides the command, said under its button.
pub const ALWAYS_WARNING: &str = "The Fonso can make these programs run any code, through their options or the project's build files, with your full access.";
/// The box that extends the third answer to the project's other worktrees.
pub const OTHER_WORKTREES: &str = "Also in this project\u{2019}s other worktrees";
pub const TITLE: &str = "Run one command outside the sandbox?";
pub const NOT_HERE: &str =
    "This computer can’t approve running this command. Answer it on your phone.";
pub const CANNOT_SHOW: &str =
    "This command has characters the app can't show, so it can't be run from here.";
pub(super) const CHECK_REFUSED: &str = "elicitation_sandbox_escape_approval_required";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    RunOnce,
    /// Always allow these programs for this project: the command runs, and
    /// the card's programs may run outside the sandbox in its project from
    /// then on.
    Always,
    Decline,
}

impl Choice {
    pub fn id(self) -> &'static str {
        match self {
            Self::RunOnce => "run_once",
            Self::Always => "always_programs",
            Self::Decline => "decline",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::RunOnce => "Run once",
            Self::Always => "Always allow these programs for this project",
            Self::Decline => "Don't run",
        }
    }

    /// Whether the answer lets the command run, independently of whether
    /// this computer needs to confirm it.
    pub fn grants(self) -> bool {
        self != Self::Decline
    }

    fn of_id(id: &str) -> Option<Self> {
        [Self::RunOnce, Self::Always, Self::Decline]
            .into_iter()
            .find(|choice| choice.id() == id)
    }
}

/// A pending card can offer answers until Cingulate refuses the route.
/// Cingulate knows whether the daemon recognized the app; the desktop cannot
/// infer that from the card or its own build. The third answer is offered
/// only on a card that Cingulate served with it.
pub fn offers(card: &Card, choice: Choice, may_answer: bool, now: i64) -> bool {
    may_answer
        && card.state == "pending"
        && card.expires_at.is_some_and(|at| now < at)
        && card
            .sandbox_escape
            .as_ref()
            .is_some_and(|details| match choice {
                Choice::Decline => true,
                // A command card can't carry a permission to sign.
                _ if card.lasting.is_some() => false,
                Choice::RunOnce => card.inputs.is_empty() && details.faithful(),
                Choice::Always => {
                    details.always.is_some() && card.inputs.is_empty() && details.faithful()
                }
            })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SandboxEscape {
    // Keep the entire review, not just the strings drawn on the card.
    projection: Value,
    pub warning: &'static str,
    pub command: Vec<CodeLine>,
    /// What the card says right under the command, when Cingulate served it
    /// with a note: that Agent Foundational Toolkit couldn't read every part of the command, so
    /// it may use files that the card doesn't name.
    pub note: Option<String>,
    pub folder: CodeLine,
    pub shell: CodeLine,
    pub background: bool,
    pub reason: CodeLine,
    /// What the third answer allows, present only when Cingulate served the
    /// card with it.
    pub always: Option<AlwaysPrograms>,
}

/// The programs "Always allow these programs for this project" lets run
/// outside the sandbox, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct AlwaysPrograms {
    /// The project's folder.
    pub project: CodeLine,
    pub programs: Vec<CodeLine>,
    /// The project's other worktrees, which the answer covers too only when
    /// the person ticks the box that names them. Empty when the project has
    /// none, and then the answer carries no box at all.
    pub worktrees: Vec<CodeLine>,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Level {
    Credentials,
    Standard,
    Strict,
}

impl Level {
    fn warning(&self) -> &'static str {
        match self {
            Self::Credentials => {
                "Runs outside the Credentials sandbox, with full access to your logins and files."
            }
            Self::Standard => {
                "Runs outside the Standard sandbox, with full access to your logins and files."
            }
            Self::Strict => {
                "Runs outside the Strict sandbox, with full access to your logins and files."
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    call_key: String,
    command: String,
    cwd: String,
    shell: String,
    escapes_level: Level,
    background: bool,
    reason: String,
    expires_in_ms: i64,
    // Absent, not null, on a card without the third answer: Cingulate
    // refuses a filing whose member is null.
    #[serde(default, deserialize_with = "present")]
    always_programs: Option<AlwaysRequest>,
}

/// Reads a member that may be left out but is never null.
fn present<'de, D, T>(from: D) -> Result<Option<T>, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(from).map(Some)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AlwaysRequest {
    project_root: String,
    programs: Vec<String>,
    #[serde(default, deserialize_with = "present")]
    worktrees: Option<Vec<String>>,
}

/// The most programs, and the most worktrees, one card names; Cingulate
/// refuses a filing with more.
const MOST_PATHS: usize = 32;
/// The longest path Cingulate takes in the program set, in bytes.
const LONGEST_PATH: usize = 1_024;

fn is_path(path: &str) -> bool {
    crate::paths::root(path).is_some() && !path.contains('\0')
}

impl AlwaysRequest {
    /// The rules Cingulate files the program set by: absolute paths of the
    /// computer the command runs on, without NUL; programs sorted with no
    /// repeats; worktrees, when named at all, at least one, none repeated and
    /// none the project's own folder.
    fn valid(&self) -> bool {
        let path = |path: &String| is_path(path) && path.len() <= LONGEST_PATH;
        let worktrees = self.worktrees.as_deref().unwrap_or_default();
        path(&self.project_root)
            && (1..=MOST_PATHS).contains(&self.programs.len())
            && self.programs.iter().all(path)
            && self.programs.windows(2).all(|pair| pair[0] < pair[1])
            && (self.worktrees.is_none() || (1..=MOST_PATHS).contains(&worktrees.len()))
            && worktrees.iter().all(path)
            && worktrees
                .iter()
                .enumerate()
                .all(|(at, tree)| *tree != self.project_root && !worktrees[..at].contains(tree))
    }
}

impl Request {
    fn valid(&self) -> bool {
        self.always_programs.as_ref().is_none_or(AlwaysRequest::valid)
            && !self.call_key.trim().is_empty()
            && !self.command.trim().is_empty()
            && self.command.chars().count() <= 2_000
            && !self.command.chars().any(|c| {
                (c.is_control() && c != '\n' && c != '\t')
                    || matches!(c, '\u{061c}' | '\u{200e}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
            && [&self.cwd, &self.shell].into_iter().all(|path| is_path(path))
            && self.reason.chars().count() <= 160
            && !self.reason.chars().any(|c| {
                matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\u{0085}' | '\u{2028}' | '\u{2029}')
            })
            && (1..=600_000).contains(&self.expires_in_ms)
    }
}

/// The longest note under the command the card takes, in characters.
const LONGEST_NOTE: usize = 500;

/// The note under the command (`commandNote`), none where Cingulate sent none.
/// It says that the card doesn't name everything the command may use, so one
/// that can't be shown is an error and not a missing note.
fn note(record: &Value) -> Result<Option<String>, ()> {
    let Some(note) = record.get("commandNote") else {
        return Ok(None);
    };
    let text = note.as_str().ok_or(())?;
    let fits = !text.trim().is_empty()
        && text.chars().count() <= LONGEST_NOTE
        && !text.chars().any(char::is_control);
    fits.then(|| Some(text.to_owned())).ok_or(())
}

impl SandboxEscape {
    pub(super) fn read(record: &Value) -> Result<Self, String> {
        let unreadable = || "The app couldn't read this command approval.".to_string();
        let request: Request =
            serde_json::from_value(record.get("sandboxEscape").ok_or_else(unreadable)?.clone())
                .map_err(|_| unreadable())?;
        if !request.valid()
            || record.get("default").and_then(Value::as_str) != Some(Choice::Decline.id())
            || record.get("onExpiry").and_then(Value::as_str) != Some("deny")
            || record.get("expiresAtMs").and_then(Value::as_i64).is_none()
            || !matches!(
                record.get("state").and_then(Value::as_str),
                Some("pending" | "answered" | "withdrawn" | "expired")
            )
            || !record
                .get("options")
                .and_then(Value::as_array)
                .is_some_and(|options| {
                    let has = |choice: Choice, effect: &str| {
                        options.iter().any(|item| {
                            item.get("id").and_then(Value::as_str) == Some(choice.id())
                                && item.get("label").and_then(Value::as_str) == Some(choice.label())
                                && item.get("effect").and_then(Value::as_str) == Some(effect)
                        })
                    };
                    let always = request.always_programs.is_some();
                    options.len() == 2 + usize::from(always)
                        && has(Choice::RunOnce, "grant")
                        && has(Choice::Decline, "decline")
                        // The third answer comes with its programs, and
                        // the programs only with it.
                        && (!always || has(Choice::Always, "grant"))
                })
        {
            return Err(unreadable());
        }
        let paths = |paths: &[String]| -> Vec<CodeLine> {
            paths
                .iter()
                .map(|path| CodeLine::read(path, false))
                .collect()
        };
        // The requester renews its wait independently of the person's
        // decision. Its deadline can change even between a list and a get.
        // The computer's time says when the card was read. The card's own
        // expiresAtMs and every other field must still match.
        let mut projection = record.clone();
        let members = projection.as_object_mut().ok_or_else(unreadable)?;
        members.remove("blockUntilMs");
        members.remove(served_time::MEMBER);
        Ok(Self {
            projection,
            warning: request.escapes_level.warning(),
            command: request
                .command
                .split('\n')
                .map(|line| CodeLine::read(line, true))
                .collect(),
            note: note(record).map_err(|()| unreadable())?,
            folder: CodeLine::read(&request.cwd, false),
            shell: CodeLine::read(&request.shell, false),
            background: request.background,
            reason: CodeLine::read(&request.reason, false),
            always: request.always_programs.map(|always| AlwaysPrograms {
                project: CodeLine::read(&always.project_root, false),
                programs: paths(&always.programs),
                worktrees: paths(always.worktrees.as_deref().unwrap_or_default()),
            }),
        })
    }

    /// The answers the card offers, in the order they are drawn and
    /// numbered: Run once, then the third answer when Cingulate served it,
    /// then Don't run.
    pub fn choices(&self) -> &'static [Choice] {
        if self.always.is_some() {
            &[Choice::RunOnce, Choice::Always, Choice::Decline]
        } else {
            &[Choice::RunOnce, Choice::Decline]
        }
    }

    /// Where `choice` stands among [`Self::choices`], counted from zero.
    pub fn position(&self, choice: Choice) -> Option<usize> {
        self.choices().iter().position(|shown| *shown == choice)
    }

    /// Whether the third answer carries the box for the project's other
    /// worktrees: only when the card names some.
    pub fn has_worktrees(&self) -> bool {
        self.always
            .as_ref()
            .is_some_and(|always| !always.worktrees.is_empty())
    }

    /// Every line drawn as the card's own text, the program set's included.
    fn lines(&self) -> impl Iterator<Item = &CodeLine> {
        self.command
            .iter()
            .chain([&self.folder, &self.shell, &self.reason])
            .chain(self.always.iter().flat_map(|always| {
                std::iter::once(&always.project)
                    .chain(&always.programs)
                    .chain(&always.worktrees)
            }))
    }

    /// Whether every line shows as it stands. A character drawn as its code
    /// point instead, in the command or in a program's path alike, keeps
    /// the answers that let the command run off the card.
    pub fn faithful(&self) -> bool {
        self.lines().all(|line| !line.has(Mark::CodePoint))
    }

    pub fn lookalikes(&self, run_offered: bool) -> Option<&'static str> {
        self.lines()
            .any(|line| line.has(Mark::Underline))
            .then_some(if run_offered {
                "Underlined characters can look like other characters. Check them before you press Run once."
            } else {
                "Underlined characters can look like other characters."
            })
    }
}

/// The command card as it is now, with what a paired computer told of its
/// clock.
pub(super) async fn read_again(
    write: &Write,
    id: &str,
    declarations: super::Features,
) -> Result<(Card, Option<Reading>), String> {
    let sent = std::time::Instant::now();
    // This get is for a command card, not a read of pending secret cards.
    let features: Vec<_> = list_features()
        .iter()
        .copied()
        .filter(|feature| {
            !matches!(
                *feature,
                super::HOUR_FEATURE
                    | super::GRANT_HOUR_FEATURE
                    | crate::saved_login_sign_in::FEATURE
                    | super::PROGRAM_INPUT_FEATURE
            )
        })
        .collect();
    let mut params = serde_json::json!({"elicitationId": id, "clientFeatures": features});
    declarations.add_recovery(write.conn(), &mut params);
    let bytes = write
        .read(Op::ConsentGet, &params, call_options())
        .await
        .map_err(|error| super::describe(&error, false))?;
    let card = super::card_from_bytes(&bytes)?;
    // This computer's own cards are on its own clock.
    let told = write
        .conn()
        .paired_fingerprint()
        .and_then(|_| Reading::of_card(&bytes, sent));
    Ok((card, told))
}

/// Rereading is part of the one attempt a press authorized. The read can
/// veto the write; it cannot start another attempt or substitute a new card.
pub(super) async fn after_check<R, Read, S, Send>(
    answer: &AnswerRequest,
    read: Read,
    now: impl FnOnce() -> i64,
    send: Send,
) -> AnswerDelivery
where
    R: std::future::Future<Output = Result<Card, String>>,
    Read: FnOnce() -> R,
    S: std::future::Future<Output = AnswerDelivery>,
    Send: FnOnce() -> S,
{
    let current = match tokio::time::timeout(crate::gate::EXPIRY, read()).await {
        Ok(Ok(card)) if card.id == answer.id() => card,
        Ok(Err(reason)) => return AnswerDelivery::NotTaken(reason),
        _ => return AnswerDelivery::NotTaken("Couldn't read the card again.".into()),
    };
    if current.sandbox_escape != answer.reviewed_command {
        return AnswerDelivery::CommandChanged(Box::new(current));
    }
    let Some(choice) = Choice::of_id(answer.choice()) else {
        return AnswerDelivery::NotTaken("That choice is no longer on the card.".into());
    };
    if !offers(&current, choice, true, now()) {
        return AnswerDelivery::NotTaken("The command no longer waits for an answer.".into());
    }
    send().await
}

#[cfg(test)]
mod always_tests;
#[cfg(test)]
mod tests;
