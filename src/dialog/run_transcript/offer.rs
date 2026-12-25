//! Which runs of a Runs execution the detail can open the transcript of,
//! and where in each transcript the run begins.
//!
//! The service names one place per run (a locator): Model Runner's session,
//! or for Thalamus the program that hosted the run and that program's own
//! session. Newer replies also name the exact chat the run's messages are
//! stored in, which is read as named, and where the run opens there: the
//! entry it opened with, else its first reply. A session can hold several
//! runs, so the session alone never says where a run is.
//!
//! Without either of those ids, the run's first message comes from the
//! run's own calls and this computer's step feed. For a Model Runner run it
//! is the earliest step the same program recorded in the same session for
//! the same run id that names a message. For a turn Thalamus ran on its
//! own, the turn's calls, in the order the service made them, come first:
//! a call can give the id of the reply it stored, and a stored step can
//! name its message and no run, so the first call that names a message for
//! the run decides, and only without one does the run's own earliest step
//! ([`run_start`]). A job's calls belong to all its runs, so they never
//! say where one starts. Nothing else stands in for it: not another member
//! of the execution, not a time near the run, and not the session's newest
//! message. An id given in a shape this app can't read, or a stored chat
//! that contradicts the place the service names, opens nothing. Nothing
//! here asks the daemon or any of its modules for anything: the locators,
//! the feed and the calls are the ones the app already holds.
//!
//! Both of OpenCode's stores bill as one program, but each chat is read
//! under its own store's name. An older turn without a recorded chat needs
//! a matching local chat. Its steps and billing session can come from the
//! same ledger, so neither proves a chat binding for the other.

use alfonso_core::analytics::runs::words;
use alfonso_core::history::RunIdentity;
use alfonso_core::model::harness_name;
use alfonso_core::wire::runs::v2::{
    Execution, ExecutionId, ExecutionKey, Locator, RunHandle, RunnerKind, Transcript,
};
use alfonso_core::wire::runs::{Item, Reference};
use alfonso_core::wire::steps::Steps;
use alfonso_core::wire::steps::run_start::{self, Call};
use alfonso_core::wire::transcript::{Key, Message, Readable, Role, State, Transcripts};

/// The detail's button, which opens a run's transcript or the menu of runs.
pub(crate) const OPEN: &str = "Open transcript";
/// The reader's title.
pub(crate) const TITLE: &str = "Run transcript";
/// Said while the reader looks for the run's message in its transcript.
pub(crate) const FINDING: &str = "Finding this run\u{2026}";
/// Said in place of the button for a job that has made no run yet.
pub(crate) const NO_RUNS: &str = "This job has no runs yet.";
/// Said for a run whose transcript this computer can't read: the service
/// gave no place for it, or a place this app can't use.
pub(crate) const ELSEWHERE: &str = "This transcript isn\u{2019}t available on this computer.";
/// Said for a run whose first message isn't known or can't be found.
pub(crate) const NO_MESSAGE: &str = "The message for this run isn\u{2019}t available.";

/// Why one run's transcript can't be opened.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unavailable {
    /// The service names no place this computer can read: an unknown
    /// runner, no run id, no session, a Thalamus run without the program
    /// that hosted it, a stored chat this app can't read or that
    /// contradicts that place, or a chat this app reads from another
    /// computer.
    Elsewhere,
    /// The place is known, but nothing names the run's message, or what
    /// names it can't be read or is contradicted.
    NoMessage,
}

impl Unavailable {
    pub(crate) fn words(self) -> &'static str {
        match self {
            Self::Elsewhere => ELSEWHERE,
            Self::NoMessage => NO_MESSAGE,
        }
    }
}

/// One run whose transcript can be opened, at its own first message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Target {
    /// The execution the run belongs to, by its whole key, which names the
    /// computer that recorded it.
    pub execution: ExecutionKey,
    pub runner: RunnerKind,
    pub identity: RunIdentity,
    /// The place the service names for the run, as it named it.
    pub locator: Box<Locator>,
    /// The chat the transcript is read from: the program and its session.
    pub chat: Key,
    /// The id of the message in that chat the run opens at.
    pub message: String,
    /// What that message is to the run.
    pub opening: Opening,
    /// The run's program or runner, by the name the person knows.
    pub name: String,
}

/// What the message a run opens at is to the run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Opening {
    /// The entry the service recorded the run opening with. It can be the
    /// prompt the run answered, so whoever wrote it, it is where the run
    /// begins; it is matched by its exact id and nothing else stands for
    /// it.
    Start,
    /// The first reply the run's model wrote, as the service recorded it,
    /// as one of the run's calls stored it, or as a step names it. Only
    /// the model's own reply can be that.
    Reply,
}

impl Target {
    /// Whether `other` opens the same run in the same chat, whatever
    /// message the feed names for it now.
    pub(crate) fn same_run(&self, other: &Target) -> bool {
        self.execution == other.execution
            && self.runner == other.runner
            && self.identity == other.identity
            && self.chat == other.chat
    }
}

/// What this computer holds that says where an execution's runs are read
/// and where each begins.
pub(crate) struct Held<'a, E> {
    /// This computer's step feed.
    pub steps: &'a Steps,
    /// The execution's calls, oldest first, while the detail holds them as
    /// the service last gave them for this very execution; otherwise none.
    pub calls: &'a [Item],
    /// The chat of the execution's Alfonso as this app knows it now, and
    /// whether that Alfonso is read from another computer.
    pub home: Option<(Key, bool)>,
    /// Whether this app reads a chat from another computer, which never
    /// counts as this computer's transcript.
    pub elsewhere: E,
}

/// One row of the menu of runs, in the service's order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    /// "Run 1 · Model Runner", "Run 2 · Pi" and so on.
    pub label: String,
    pub run: Result<Target, Unavailable>,
}

/// What the detail offers for the execution's transcript.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Offer {
    /// No button: these words stand in its place.
    Nothing(&'static str),
    /// The one run, which the button opens.
    One(Target),
    /// Several runs, at least one of which can be opened: the button opens
    /// a menu of them all, with those that can't be opened disabled.
    Menu(Vec<Entry>),
}

/// What the detail of `execution` offers, with the runs' chats and first
/// messages from what `held` says.
pub(crate) fn offer(execution: &Execution, held: &Held<impl Fn(&Key) -> bool>) -> Offer {
    let locators = match &execution.transcript {
        Some(Transcript::Runs(locators)) if !locators.is_empty() => locators,
        Some(Transcript::NoRuns) => return Offer::Nothing(NO_RUNS),
        // No place, a reason the app doesn't show by its code, or an empty
        // list of runs.
        _ => return Offer::Nothing(ELSEWHERE),
    };
    let entries: Vec<Entry> = locators
        .iter()
        .enumerate()
        .map(|(at, locator)| Entry {
            label: format!("Run {} \u{b7} {}", at + 1, name(locator)),
            run: target(execution, locator, held),
        })
        .collect();
    if let [one] = entries.as_slice() {
        return match &one.run {
            Ok(target) => Offer::One(target.clone()),
            Err(why) => Offer::Nothing(why.words()),
        };
    }
    let mut reasons = entries.iter().filter_map(|entry| entry.run.as_ref().err());
    match reasons.next() {
        Some(first) if entries.iter().all(|entry| entry.run.is_err()) => {
            // When every run is unavailable for the same reason, that reason
            // is said; when the reasons differ, the general one is.
            let shared = reasons.all(|why| why == first);
            Offer::Nothing(if shared { first.words() } else { ELSEWHERE })
        }
        _ => Offer::Menu(entries),
    }
}

/// The run's program or runner: Model Runner, the program that hosted a
/// Thalamus run, or Thalamus when the service leaves that program out.
fn name(locator: &Locator) -> String {
    match locator.runner {
        None => words::UNKNOWN_RUNNER.into(),
        Some(RunnerKind::Broca) => words::runner_name(RunnerKind::Broca).into(),
        Some(RunnerKind::Thalamus) => match nonempty(locator.host_harness.as_deref()) {
            Some(program) => harness_name(program),
            None => words::runner_name(RunnerKind::Thalamus).into(),
        },
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.filter(|value| !value.is_empty())
}

/// The run `locator` of `execution` names, with the message it opens at,
/// or why it can't be opened.
pub(crate) fn target(
    execution: &Execution,
    locator: &Locator,
    held: &Held<impl Fn(&Key) -> bool>,
) -> Result<Target, Unavailable> {
    let runner = locator.runner.ok_or(Unavailable::Elsewhere)?;
    let chat = chat(locator, held)?;
    let (message, opening) = opening(execution, locator, runner, held, &chat)?;
    let identity = match &locator.run_id {
        Some(run) => RunIdentity::Billed(run.clone()),
        None if runner == RunnerKind::Thalamus && matches!(locator.chat, Reference::Given(_)) => {
            match opening {
                Opening::Start => RunIdentity::Start(message.clone()),
                Opening::Reply => RunIdentity::FirstReply(message.clone()),
            }
        }
        None => return Err(Unavailable::Elsewhere),
    };
    Ok(Target {
        execution: execution.key.clone(),
        runner,
        identity,
        locator: Box::new(locator.clone()),
        chat,
        message,
        opening,
        name: name(locator),
    })
}

/// The message run `locator` of `execution` opens at in chat `chat`, and
/// what it is to the run. The entry the service recorded the run opening
/// with comes first, then the first reply it recorded; an id of either
/// that this app can't read opens nothing rather than letting the next
/// stand in. Without either, the first message of run `run_id` of
/// `runner` as the run's calls and the step feed name it.
fn opening(
    execution: &Execution,
    locator: &Locator,
    runner: RunnerKind,
    held: &Held<impl Fn(&Key) -> bool>,
    chat: &Key,
) -> Result<(String, Opening), Unavailable> {
    for (recorded, opening) in [
        (&locator.start_mid, Opening::Start),
        (&locator.first_reply_mid, Opening::Reply),
    ] {
        match recorded {
            Reference::Given(message) => return Ok((message.clone(), opening)),
            Reference::Unreadable(_) => return Err(Unavailable::NoMessage),
            Reference::Absent => {}
        }
    }
    let run_id = locator.run_id.as_deref().ok_or(Unavailable::NoMessage)?;
    let message = match runner {
        RunnerKind::Broca => anchor(held.steps, chat, run_id),
        RunnerKind::Thalamus => {
            // Only a turn Thalamus ran on its own has calls that are all
            // this run's: a job's calls belong to all of its runs.
            let calls = if lone_turn(execution) {
                held.calls
            } else {
                &[]
            };
            let calls = calls.iter().map(|call| Call {
                step_ref: call.step_ref.as_deref(),
                reply: call.reply_mid.as_deref(),
            });
            run_start::first_message(held.steps, (&chat.0, &chat.1), run_id, calls)
        }
    };
    message
        .map(|message| (message, Opening::Reply))
        .ok_or(Unavailable::NoMessage)
}

/// Whether `execution` is a turn Thalamus ran on its own, with the one
/// place the service names for it.
fn lone_turn(execution: &Execution) -> bool {
    matches!(
        execution.key.id,
        ExecutionId::Run(RunHandle::Thalamus { .. })
    ) && matches!(
        &execution.transcript,
        Some(Transcript::Runs(locators))
            if matches!(locators.as_slice(), [one] if one.runner == Some(RunnerKind::Thalamus))
    )
}

/// The chat run `locator` is read from, or why it can't be read here.
/// The chat the service recorded the run's messages in is read as named.
/// Without one, Model Runner's chat is its own session under `broca`, and
/// a Thalamus run's is the hosting program's session ([`hosted`]). A
/// recorded chat that can't be read, or that contradicts the place the
/// service names, is no chat to read. A chat this app reads from another
/// computer is never this computer's.
pub(crate) fn chat(
    locator: &Locator,
    held: &Held<impl Fn(&Key) -> bool>,
) -> Result<Key, Unavailable> {
    let runner = locator.runner.ok_or(Unavailable::Elsewhere)?;
    let stored = match &locator.chat {
        Reference::Given(chat) => Some((chat.harness.clone(), chat.session.clone())),
        Reference::Absent => None,
        Reference::Unreadable(_) => return Err(Unavailable::Elsewhere),
    };
    let chat = match runner {
        // Model Runner keeps its chats under its own name. Its locator's
        // session can be another one of its sessions than the chat, so only
        // the name is compared.
        RunnerKind::Broca => match stored {
            Some(stored) if stored.0 == "broca" => stored,
            Some(_) => return Err(Unavailable::Elsewhere),
            None => nonempty(locator.session.as_deref())
                .map(|session| ("broca".to_owned(), session.to_owned()))
                .ok_or(Unavailable::Elsewhere)?,
        },
        RunnerKind::Thalamus => hosted(locator, stored, held)?,
    };
    if (held.elsewhere)(&chat) {
        return Err(Unavailable::Elsewhere);
    }
    Ok(chat)
}

/// The chat of Thalamus run `locator`, given the chat the service recorded
/// its messages in, `stored`, if any. The chat must bill as the hosting
/// program, but a summary or worker can use a different session key in
/// Chat Views than the one the program recorded for billing. Without a
/// recorded chat, only a matching local binding for the execution's
/// Alfonso can confirm the session and say which store to read.
fn hosted(
    locator: &Locator,
    stored: Option<Key>,
    held: &Held<impl Fn(&Key) -> bool>,
) -> Result<Key, Unavailable> {
    let program = nonempty(locator.host_harness.as_deref());
    let session = nonempty(locator.host_session.as_deref());
    let host = program
        .zip(session)
        .map(|(program, session)| (program.to_owned(), session.to_owned()));
    let recorded = stored.is_some();
    let named = match stored {
        Some(stored) => {
            if program.is_some_and(|program| !run_start::same_host(program, &stored.0)) {
                return Err(Unavailable::Elsewhere);
            }
            stored
        }
        None => host.clone().ok_or(Unavailable::Elsewhere)?,
    };
    let home = held.home.as_ref().filter(|((program, session), _)| {
        *session == named.1 && run_start::same_host(program, &named.0)
    });
    let chat = match (home, recorded) {
        (Some((_, true)), _) | (None, false) => return Err(Unavailable::Elsewhere),
        (Some((home, false)), false) => home.clone(),
        (_, true) => named.clone(),
    };
    // Check an alias only in the same chat. A billing id can independently
    // name a different chat on another computer.
    let alias = host.as_ref().filter(|key| key.1 == named.1);
    let elsewhere = [Some(&named), alias]
        .into_iter()
        .flatten()
        .any(|chat| (held.elsewhere)(chat));
    if elsewhere {
        return Err(Unavailable::Elsewhere);
    }
    Ok(chat)
}

/// The id of run `run_id`'s first message in chat `chat`: of the steps the
/// feed holds for that program, session and run that name a message, the
/// one recorded first, and of two recorded at once, the one with the lower
/// step reference. The feed lists a session's steps in no order.
pub(crate) fn anchor(steps: &Steps, chat: &Key, run_id: &str) -> Option<String> {
    let (program, session) = chat;
    steps
        .session_rows(session)
        .filter(|step| {
            step.harness() == program && step.session() == session && step.run_id() == Some(run_id)
        })
        .filter_map(|step| {
            let message = step.message_id().filter(|id| !id.is_empty())?;
            Some((step.at_ms, step.step_ref(), message))
        })
        .min_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)))
        .map(|(_, _, message)| message.to_owned())
}

/// Whether a run can open at `message`, the message with the exact id the
/// run opens at, which is `opening` to the run. The entry the service
/// recorded the run opening with can be anyone's, the prompt included.
/// Anything else must be a reply the model wrote: a message the person,
/// the system, a module or a tool wrote never stands for the run's reply,
/// and no reply near it stands in.
pub(crate) fn opens_at(message: &Message, opening: Opening) -> bool {
    if opening == Opening::Start {
        return true;
    }
    let marks = &message.marks;
    message.role == Role::Assistant
        && marks.speaks_for.is_none()
        && marks.notice.is_none()
        && marks.sent_by.is_none()
        && !marks.hand_off
}

/// How the search for a run's first message in its transcript stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Finding {
    /// The chat isn't held yet, or a read of it is out.
    Wait,
    /// The message isn't among those held; the page before them is next.
    ReadOlder,
    /// The chat holds the message.
    Held,
    /// The chat can't be read, or holds everything back to its start and
    /// the message isn't in it.
    Missing,
}

/// Where the search for message `message` in chat `chat` stands.
pub(crate) fn finding(transcripts: &Transcripts, chat: &Key, message: &str) -> Finding {
    if transcripts.is_not_readable(chat) {
        return Finding::Missing;
    }
    let Some(held) = transcripts.of(chat) else {
        return Finding::Wait;
    };
    if held.messages.iter().any(|row| row.message_id == message) {
        return Finding::Held;
    }
    if matches!(held.readable, Readable::NotReadable | Readable::Unsupported)
        || matches!(held.state, State::Failed(_))
    {
        return Finding::Missing;
    }
    if held.reading_older
        || matches!(
            held.state,
            State::Idle | State::Loading | State::Unlocking(_)
        )
    {
        return Finding::Wait;
    }
    if held.older.is_none() || matches!(held.state, State::Empty(_)) || held.older_error.is_some() {
        return Finding::Missing;
    }
    if transcripts.older_request(chat).is_some() {
        Finding::ReadOlder
    } else {
        Finding::Wait
    }
}
