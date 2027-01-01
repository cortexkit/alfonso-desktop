//! The setup sheet: what its right side shows for where setup is, its
//! buttons and keys, the checklist of parts, and the operations its presses
//! name to the input gate. Setup's own words come from its stream; the
//! constants here are the sheet's frame words around them.

use crate::doctor::{Completion, ErrorEvent};
use crate::gate::Operation;
use crate::module_names;
use crate::phrases::capitalized;
use crate::setup::inputs::Entry;
use crate::setup::state::{Open, Outcome, Part, SetupState};
use crate::setup::{
    Action, Choice, NoteKind, PartState, Plan, Protection, Question, QuestionKind, SecretRequest,
    Select, SummaryNote,
};
pub use crate::sizes::size;
use crate::stack::Unfinished;

use super::doctor::StartFailure;

pub mod open_app;
pub mod operator_prompt;
pub mod program;
pub mod safety;
#[cfg(test)]
mod tests;

pub const TITLE: &str = "Set up CortexKit";
pub const WORKING: &str = "Setting up CortexKit";
/// The same for a run of one part, whose sheet is already named after it.
pub const WORKING_ON_ONE: &str = "Setting this up";
pub const ON_THIS_COMPUTER: &str = "on this computer";
pub const KEEP_USING: &str = "You can keep using this computer. Setup asks when it needs you.";
pub const PROMPT_TITLE: &str = "Verify it\u{2019}s you";
pub const PROMPT_NOTE: &str =
    "The prompt comes from the computer, not from Alfonso. Setup waits until you answer it.";
/// A completed run, not the file check when the installer opens again.
pub const DONE: &str = "CortexKit is set up";
pub const NEXT: &str = "NEXT";
/// Over the parts that are installed but can't do all of their work yet.
pub const NOT_READY: &str = "NOT READY YET";
/// How settings protection stands once setup is through.
pub const PROTECTION_ON: &str =
    "Settings protection is on: changes to important settings ask you first.";
pub const PROTECTION_OFF: &str = "Settings protection is off.";
pub const RECOVERY_KEY: &str = "Recovery key";
pub const RECOVERY_KEY_LATER: &str = "Not set up yet. In Alfonso, open Sign-ins & keys to make one, or to use the one from your other computer.";
pub const STOPPING: &str = "Stopping setup";
pub const STOPPED: &str = "Setup stopped";
pub const NOTHING_CHANGED: &str = "Nothing changed";
pub const DIDNT_RUN: &str = "Setup didn’t run";
pub const DIDNT_FINISH: &str = "Setup didn’t finish";
pub const NO_RESULT: &str = "Setup ended without a result";
pub const NO_RESULT_NOTE: &str = "Open the setup log to see how far it got.";
pub const TOO_OLD: &str = "This computer’s CortexKit is too old to set up from Alfonso";
/// Between them stands the command, drawn as code. The update dialog says
/// the same of its own command.
pub const TOO_OLD_NOTE: [&str; 2] = ["Run ", " in a terminal."];
pub const TOO_OLD_COMMAND: &str = "ck setup";
pub const CONTINUE: &str = "Continue";
pub const SKIP_WORDS: &str = "Skip for now";
pub const STOP: &str = "Hold to stop setup";
/// The button of a setup the person stopped: the next run goes on where it
/// stopped.
pub const GO_ON: &str = "Continue setup";
pub const TRY_AGAIN: &str = "Try again";
pub const WAITING_FOR_RESTART: &str = "Still stopping the last setup run…";
pub const OPEN_LOG: &str = "Open the setup log";
pub const CLOSE: &str = "Close";
pub const CHOOSE: &str = "Choose";
pub const NEXT_WORD: &str = "Next word";
/// Setup's word for a part whose file is on its way, and what the row says
/// once the whole file is here.
const DOWNLOADING: &str = "Downloading";
const DOWNLOADED: &str = "Downloaded";
pub const WAITING_TO_INSTALL: &str = "Waiting to install";
pub const WAITING_TO_UPDATE: &str = "Waiting to update";
pub const WAITING_TO_SET_UP: &str = "Waiting to set up";
pub const WAITING_TO_REMOVE: &str = "Waiting to remove";
/// What a part says that setup was still working on when it ended.
pub const NOT_INSTALLED: &str = "Not installed";
pub const NOT_UPDATED: &str = "Not updated";
pub const NOT_SET_UP: &str = "Not set up";
pub const NOT_REMOVED: &str = "Not removed";
/// Stop setup takes the same hold as Stop on a reply: it interrupts work
/// under way.
pub const STOP_HOLD: std::time::Duration = crate::wire::stop::STOP_HOLD;

/// A start the person pressed after the preceding run reported its result,
/// but before its child exited. The deadline uses the window's frame clock.
#[derive(Clone, Copy, Debug)]
pub struct RestartWait {
    deadline: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RestartAction {
    WaitUntil(f64),
    EndPrevious,
    WaitForExit,
    Start,
}

impl RestartWait {
    pub fn can_wait(state: &SetupState) -> bool {
        matches!(state.run.completion, Completion::Ended { .. })
    }

    pub fn new(now: f64) -> Self {
        Self {
            deadline: Some(now + 10.),
        }
    }

    /// Ask to end the previous child only once, and still wait for its exit
    /// before starting another run.
    pub fn poll(&mut self, now: f64, child_running: bool) -> RestartAction {
        if !child_running {
            return RestartAction::Start;
        }
        match self.deadline {
            Some(deadline) if now < deadline => RestartAction::WaitUntil(deadline),
            Some(_) => {
                self.deadline = None;
                RestartAction::EndPrevious
            }
            None => RestartAction::WaitForExit,
        }
    }
}

/// The left column's heading: "21 PARTS".
pub fn parts_heading(count: usize) -> String {
    if count == 1 {
        "1 PART".into()
    } else {
        format!("{count} PARTS")
    }
}

/// The head's second line: "CortexKit 0.17.10 · on this computer", once
/// setup has said which release it sets up.
pub fn subtitle(state: &SetupState) -> Option<String> {
    let version = state.start.as_ref()?.version.as_deref()?;
    Some(format!("CortexKit {version} · {ON_THIS_COMPUTER}"))
}

/// How the run that a part belongs to stands, which decides what the part's
/// row can say of itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// The person hasn't agreed to the plan, or never did.
    Planned,
    /// Setup is carrying the plan out, and may be stopping.
    UnderWay,
    /// Setup began, and said how it ended.
    Ended,
    /// Setup began, and its program was gone before it said how it ended.
    Lost,
}

pub fn standing(state: &SetupState) -> Standing {
    match &state.run.completion {
        _ if !state.confirmed() => Standing::Planned,
        Completion::Running => Standing::UnderWay,
        Completion::Ended { .. } => Standing::Ended,
        Completion::TooOld | Completion::Unknown { .. } => Standing::Lost,
    }
}

/// The mark in front of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartMark {
    Waiting,
    Working,
    Done,
    /// Left out, or left for later.
    Left,
    Limited,
    Failed,
}

impl PartMark {
    /// Whether setup is through with the part, which [`done_line`] counts.
    fn through(self) -> bool {
        matches!(self, Self::Done | Self::Left | Self::Limited)
    }
}

/// What setup's last report on a part still says: nothing for a part it was
/// working on when the run ended, since nothing is at work any more.
fn stands(part: &Part, run: Standing) -> Option<&PartState> {
    part.state.as_ref().filter(|state| {
        run == Standing::UnderWay || !matches!(state, PartState::Working | PartState::ModelDownload)
    })
}

/// The mark of a part. One that setup keeps as it is has nothing to wait
/// for: it is done from the moment setup begins.
pub fn part_mark(part: &Part, run: Standing) -> PartMark {
    match stands(part, run) {
        None if part.plan.action == Action::Keep && run != Standing::Planned => PartMark::Done,
        None | Some(PartState::Waiting | PartState::Other(_)) => PartMark::Waiting,
        Some(PartState::Working | PartState::ModelDownload) => PartMark::Working,
        Some(PartState::Done) => PartMark::Done,
        Some(PartState::Skipped | PartState::NotNow) => PartMark::Left,
        Some(PartState::Limited) => PartMark::Limited,
        Some(PartState::Failed) => PartMark::Failed,
    }
}

/// What a part's row says under its name: the plan's phrase until setup
/// reports on it, then setup's own words, with the bytes moved so far. Once
/// all of them are here it is downloaded, until setup names its next step.
/// While setup is carrying the plan out, a part it hasn't reached yet says it
/// waits its turn instead of what the plan would do. A part cut off at work
/// says that it didn't come about, or, where nobody said how setup ended,
/// only what the plan was.
pub fn part_line(part: &Part, run: Standing) -> String {
    let cut = part.state.is_some() && stands(part, run).is_none();
    let Some(text) = part.text.as_ref().filter(|_| !cut) else {
        let words = match run {
            Standing::UnderWay => waiting(&part.plan.action),
            Standing::Ended if cut => not_done(&part.plan.action),
            _ => None,
        };
        return words.map_or_else(|| capitalized(&part.plan.planned), str::to_owned);
    };
    let text = capitalized(text);
    match (&part.state, part.done_bytes, part.total_bytes) {
        (Some(PartState::Working), Some(done), Some(total)) if total > 0 && done >= total => {
            if text == DOWNLOADING {
                DOWNLOADED.into()
            } else {
                text
            }
        }
        (Some(PartState::Working), Some(done), Some(total)) => {
            format!("{text}, {} of {}", size(done), size(total))
        }
        (Some(PartState::Working), Some(done), None) => format!("{text}, {}", size(done)),
        _ => text,
    }
}

/// Setup downloads the installer before it can list the components. This
/// progress belongs to that download alone, not to the installation plan.
pub fn first_download(state: &SetupState) -> Option<(String, f32)> {
    let download = state.download?;
    let (done, total) = (download.done_bytes, download.total_bytes);
    let percent = (u128::from(done) * 100).checked_div(u128::from(total))?;
    Some((
        format!(
            "Downloading CortexKit: {percent}% ({} of {})",
            size(done),
            size(total)
        ),
        done as f32 / total as f32,
    ))
}

/// How far a part's bytes have come, from 0 to 1, while they move and both
/// counts are known.
pub fn part_progress(part: &Part, run: Standing) -> Option<f32> {
    match (stands(part, run), part.done_bytes, part.total_bytes) {
        (Some(PartState::Working | PartState::ModelDownload), Some(done), Some(total))
            if total > 0 =>
        {
            Some((done as f32 / total as f32).clamp(0., 1.))
        }
        _ => None,
    }
}

/// Whether setup is carrying out the plan the person agreed to and hasn't
/// ended. Before that the parts list is the plan, and says what setup would
/// do; after it, what setup did.
pub fn under_way(state: &SetupState) -> bool {
    state.running() && state.confirmed()
}

/// What a part setup hasn't reached yet says while setup is under way. A
/// part setup keeps as it is, or one whose action the app doesn't know,
/// keeps the plan's own phrase.
fn waiting(action: &Action) -> Option<&'static str> {
    match action {
        Action::Install => Some(WAITING_TO_INSTALL),
        Action::Update => Some(WAITING_TO_UPDATE),
        Action::Configure => Some(WAITING_TO_SET_UP),
        Action::Remove => Some(WAITING_TO_REMOVE),
        Action::Keep | Action::Other(_) => None,
    }
}

/// What a part says that setup was working on when it ended.
fn not_done(action: &Action) -> Option<&'static str> {
    match action {
        Action::Install => Some(NOT_INSTALLED),
        Action::Update => Some(NOT_UPDATED),
        Action::Configure => Some(NOT_SET_UP),
        Action::Remove => Some(NOT_REMOVED),
        Action::Keep | Action::Other(_) => None,
    }
}

/// The row of the part setup is on now, which the parts list keeps in
/// sight while setup is under way: the part setup reported on last, until
/// it is through; else a part at work; else the next part setup hasn't
/// finished, in the plan's order from the last one it reported on. Setup
/// doesn't always go down the plan in order (it can come back to a part
/// already through), so the next part counts from where it is. A part
/// setup keeps as it is needs no work, and never holds the list until
/// setup reports on it. None before the person agrees to the plan, once
/// setup ends, and once every part is through.
pub fn part_in_progress(state: &SetupState) -> Option<usize> {
    if !under_way(state) {
        return None;
    }
    let parts = &state.parts;
    let through = |at: usize| part_mark(&parts[at], Standing::UnderWay).through();
    let latest = state.latest_part().filter(|&at| at < parts.len());
    // Several parts can download at the same time and take turns to report.
    // The list then stays at the first of them until that one is here.
    let mut loading = (0..parts.len()).filter(|&at| downloads(&parts[at]) == Some(true));
    let first = loading.next();
    if first.is_some()
        && (loading.next().is_some()
            || latest.is_some_and(|at| downloads(&parts[at]) == Some(false)))
    {
        return first;
    }
    if let Some(at) = latest.filter(|&at| !through(at)) {
        return Some(at);
    }
    let working = parts.iter().position(|part| {
        matches!(
            part.state,
            Some(PartState::Working | PartState::ModelDownload)
        )
    });
    if working.is_some() {
        return working;
    }
    let after = latest.map_or(0, |at| at + 1);
    (after..parts.len())
        .chain(0..after)
        .find(|&at| !through(at))
}

/// Whether a part's bytes are still on their way: false once all of them are
/// here, None for a part that downloads nothing now.
fn downloads(part: &Part) -> Option<bool> {
    match (&part.state, part.done_bytes, part.total_bytes) {
        (Some(PartState::Working), Some(done), Some(total)) if total > 0 => Some(done < total),
        _ => None,
    }
}

/// How much of all the parts' downloads is here, and how much there is.
/// Parts download at the same time, so no single one says how far it all is.
/// None where the plan has nothing to download.
pub fn downloaded(state: &SetupState) -> Option<(u64, u64)> {
    let (done, total) = state
        .parts
        .iter()
        .map(|part| {
            let total = part.total_bytes.unwrap_or(part.plan.download_bytes);
            (part.done_bytes.unwrap_or(0).min(total), total)
        })
        .fold((0_u64, 0_u64), |sum, part| {
            (sum.0.saturating_add(part.0), sum.1.saturating_add(part.1))
        });
    (total > 0).then_some((done, total))
}

/// How long after the person scrolls the parts list themselves it stays
/// where they left it, in seconds: long enough to read a row they scrolled
/// to, short enough that a part starting soon after is still followed.
pub const HAND_PAUSE: f64 = 5.;

/// Following the part in progress down the parts list. Each time setup
/// says something new, the row of the part in progress is kept in sight:
/// brought into sight when setup moves on to another part, and kept there
/// as the row grows with its progress. A scroll by the person stops that
/// until setup moves on to another part at least [`HAND_PAUSE`] after it;
/// a part that starts sooner leaves the list where the person put it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Follow {
    /// The part in progress the last time setup said something.
    followed: Option<usize>,
    /// When the person last scrolled the list, by the window's clock.
    by_hand: Option<f64>,
    /// The person scrolled the list, and setup hasn't moved on to another
    /// part since, late enough to follow it again.
    held: bool,
}

impl Follow {
    /// The person scrolled the list at `now`.
    pub fn scrolled_by_hand(&mut self, now: f64) {
        self.by_hand = Some(now);
        self.held = true;
    }

    /// The row to keep in sight now that setup has said something new, at
    /// `now`, given the part in progress ([`part_in_progress`]). None while
    /// the person's scroll holds the list.
    pub fn next(&mut self, in_progress: Option<usize>, now: f64) -> Option<usize> {
        if std::mem::replace(&mut self.followed, in_progress) != in_progress {
            self.held = self.by_hand.is_some_and(|at| now - at < HAND_PAUSE);
        }
        in_progress.filter(|_| !self.held)
    }
}

/// The plan's sentence: "CortexKit 0.17.10, 3 parts. About 36 MB to
/// download."
pub fn plan_line(plan: &Plan, version: Option<&str>) -> String {
    let count = plan.parts.len();
    let parts = if count == 1 {
        "1 part".to_owned()
    } else {
        format!("{count} parts")
    };
    let mut line = match version {
        Some(version) => format!("CortexKit {version}, {parts}."),
        None => format!("{}.", capitalized(&parts)),
    };
    if plan.total_download_bytes > 0 {
        line.push_str(&format!(
            " About {} to download.",
            size(plan.total_download_bytes)
        ));
    }
    line
}

/// The plan's promise, naming the choice that goes ahead.
pub fn plan_note(go: &str) -> String {
    format!(
        "Nothing changes on this computer until you choose {go}. You can stop setup at any point."
    )
}

/// How many parts setup is through with, by the marks the rows have.
pub fn done(state: &SetupState) -> usize {
    let run = standing(state);
    let parts = state.parts.iter();
    parts.filter(|part| part_mark(part, run).through()).count()
}

/// How many parts are through, out of all the plan lists.
pub fn done_line(state: &SetupState) -> String {
    format!("{} of {} parts done.", done(state), state.parts.len())
}

/// How far a setup came that stopped part-way, and that nothing of it is lost.
/// None when it stopped before it had a plan.
pub fn stopped_line(state: &SetupState) -> Option<String> {
    (!state.parts.is_empty()).then(|| {
        format!(
            "{} Setup can go on from here at any time.",
            done_line(state)
        )
    })
}

/// The follow-ups for the page of `step`. The recovery key is made in
/// Alfonso, which isn't there yet when setup stopped part-way.
pub fn follow_ups<'a>(
    step: &Step<'_>,
    state: &'a SetupState,
) -> impl Iterator<Item = &'a SummaryNote> {
    let stopped = matches!(step, Step::Stopped | Step::Unfinished);
    let notes = state.notes.iter();
    notes.filter(move |note| !stopped || note.kind != NoteKind::RecoveryKey)
}

pub fn notices<'a>(step: &Step<'_>, state: &'a SetupState) -> impl Iterator<Item = &'a str> {
    let question = matches!(
        step,
        Step::Plan { .. }
            | Step::Question(_)
            | Step::Checklist(_)
            | Step::Unanswerable(_)
            | Step::Words(_)
    );
    let working = matches!(step, Step::Working);
    (!state.running())
        .then_some(state.notices.as_slice())
        .into_iter()
        .flatten()
        .map(String::as_str)
        .chain(
            question
                .then(|| state.question_notices())
                .into_iter()
                .flatten(),
        )
        .chain(
            working
                .then(|| state.working_notices())
                .into_iter()
                .flatten(),
        )
}

/// The recovery words' note, for `count` words.
pub fn words_note(count: usize) -> String {
    format!(
        "You can paste all {count} at once. Setup hands them to the vault. Neither keeps a copy: they are never saved, logged or shown. Skip for now, and setup tells you how to add them later."
    )
}

/// A follow-up on the last page: its name, when it is one the page words
/// itself, what it says, and the quieter lines under it.
#[derive(Debug, PartialEq, Eq)]
pub struct NoteWords<'a> {
    pub name: Option<&'static str>,
    pub text: &'a str,
    pub lines: &'a [String],
}

/// Setup's note about the recovery key comes whenever there is none yet, and
/// its text is worded for a terminal, so the page says what to do in Alfonso
/// instead. Every other note keeps its text, also one of a kind the app
/// doesn't know.
pub fn note_words(note: &SummaryNote) -> NoteWords<'_> {
    if note.kind == NoteKind::RecoveryKey {
        return NoteWords {
            name: Some(RECOVERY_KEY),
            text: RECOVERY_KEY_LATER,
            lines: &[],
        };
    }
    NoteWords {
        name: None,
        text: &note.text,
        lines: &note.lines,
    }
}

/// The parts that can't do all of their work yet, each with what setup says
/// is missing. The parts list says the same, but its end is out of sight when
/// setup finishes, and a narrow window leaves the list out.
pub fn not_ready(state: &SetupState) -> Vec<(&str, String)> {
    state
        .parts
        .iter()
        .filter(|part| part.state == Some(PartState::Limited))
        .filter_map(|part| {
            let text = part
                .text
                .as_deref()
                .filter(|text| !text.trim().is_empty())?;
            Some((part.plan.name.as_str(), capitalized(text)))
        })
        .collect()
}

/// What the last page names as missing: the parts that can't do all of their
/// work yet ([`not_ready`]), then what `ck` lists as left undone and the page
/// doesn't name already. A part setup reported on stands for everything `ck`
/// lists under the same id, since its sentence speaks of all of it, and a
/// follow-up about the recovery key or the safety level names those two.
pub fn missing<'a>(state: &'a SetupState, unfinished: &'a [Unfinished]) -> Vec<(&'a str, String)> {
    let named = |component: &str| {
        let follow_up = match component {
            "recovery_key" => Some(NoteKind::RecoveryKey),
            "safety_level" => Some(NoteKind::SafetyLevel),
            _ => None,
        };
        follow_up.is_some_and(|kind| state.notes.iter().any(|note| note.kind == kind))
            || state.parts.iter().any(|part| {
                part.state == Some(PartState::Limited) && part.plan.component == component
            })
    };
    let mut rows = not_ready(state);
    rows.extend(
        unfinished
            .iter()
            .filter(|row| !named(&row.component))
            .map(|row| (row.name.as_str(), row.text.clone())),
    );
    rows
}

/// The sentence for how settings protection stands. Setup's last page and
/// an update's end page share one wording for one fact.
pub fn protection_words(protection: &Protection) -> String {
    match protection {
        Protection::On => PROTECTION_ON.into(),
        Protection::Off(None) => PROTECTION_OFF.into(),
        Protection::Off(Some(reason)) => format!("{PROTECTION_OFF} {reason}"),
    }
}

/// The last page's words about settings protection. None when setup said
/// nothing of it.
pub fn protection_line(state: &SetupState) -> Option<String> {
    state
        .summary
        .as_ref()?
        .settings_protection
        .as_ref()
        .map(protection_words)
}

/// Why the part that stopped setup isn't there: the error setup ended with,
/// which says what to do next, or what it said of the part itself.
pub fn failure_line<'a>(part: &'a Part, state: &'a SetupState) -> Option<&'a str> {
    let error = state.error.as_ref().map(|error| error.sentence.as_str());
    error.or(part.text.as_deref())
}

/// A question's text under one heading, or before the first one.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Passage<'a> {
    pub heading: Option<&'a str>,
    pub lines: Vec<&'a str>,
}

/// A question's body with its headings told apart from the text under them.
pub fn passages(question: &Question) -> Vec<Passage<'_>> {
    let mut passages: Vec<Passage<'_>> = Vec::new();
    for (at, line) in question.body.iter().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        if is_heading(question, at, line) {
            passages.push(Passage {
                heading: Some(line),
                lines: Vec::new(),
            });
        } else {
            if passages.is_empty() {
                passages.push(Passage::default());
            }
            passages.last_mut().unwrap().lines.push(line);
        }
    }
    passages
}

/// Whether entry `at` of `question`'s body is a heading. The administrator's
/// question had headings before `ck` marked them: there, an entry that
/// doesn't end as a sentence does is one.
fn is_heading(question: &Question, at: usize, line: &str) -> bool {
    match &question.headings {
        Some(headings) => headings.contains(&at),
        None => {
            question.kind == QuestionKind::OperatorPrompt
                && !line.trim_end().ends_with(['.', '?', '!', '…', ':'])
        }
    }
}

/// What the right side shows now.
#[derive(Debug, PartialEq, Eq)]
pub enum Step<'a> {
    /// Setup has said nothing yet.
    Starting,
    /// The plan, with setup's question about it as the buttons.
    Plan {
        plan: &'a Plan,
        question: &'a Question,
    },
    /// Any other question that takes one answer.
    Question(&'a Question),
    /// A question that takes several: the parts to have on this computer.
    Checklist(&'a Question),
    /// A question whose kind of selection the app doesn't know. It can only
    /// be left, never answered with a choice.
    Unanswerable(&'a Question),
    /// The recovery words.
    Words(&'a SecretRequest),
    /// A system prompt `ck` raised waits on the person.
    Prompt(&'a str),
    /// Parts at work.
    Working,
    Stopping,
    Done,
    /// The one part of a run that sets up only this computer's check that
    /// it can ask ended with that check working.
    OperatorPromptDone(&'a Part),
    /// That one part ended left for later or with part of it undone.
    OperatorPromptLimited(&'a Part),
    PartFailed(&'a Part),
    Stopped,
    NothingChanged,
    /// An error ended setup before or while it worked.
    Refused(&'a ErrorEvent),
    /// Exit 1 with no failed part: setup stopped part-way.
    Unfinished,
    /// The process ended without `end`.
    NoResult,
    /// An older `ck` without the stream.
    TooOld,
    /// The installed `ck` could not be found or started.
    CantRun(StartFailure<'a>),
}

pub fn step<'a>(state: &'a SetupState, failure: Option<StartFailure<'a>>) -> Step<'a> {
    if let Some(failure) = failure {
        return Step::CantRun(failure);
    }
    match &state.run.completion {
        Completion::Running => {}
        Completion::TooOld => return Step::TooOld,
        Completion::Unknown { .. } => return Step::NoResult,
        Completion::Ended { outcome, .. } => {
            return match outcome {
                Outcome::Finished => Step::Done,
                Outcome::NothingChanged => Step::NothingChanged,
                Outcome::Stopped => Step::Stopped,
                _ => {
                    if let Some(part) = state.failed_part() {
                        Step::PartFailed(part)
                    } else if let Some(error) = &state.error {
                        Step::Refused(error)
                    } else {
                        Step::Unfinished
                    }
                }
            };
        }
    }
    if state.stopping {
        return Step::Stopping;
    }
    match state.open() {
        Some(Open::Secret(request)) => return Step::Words(request),
        Some(Open::Question(question)) => {
            return match (&question.select, &question.kind, &state.plan) {
                (Some(Select::Many), _, _) => Step::Checklist(question),
                (Some(Select::Other(_)), _, _) => Step::Unanswerable(question),
                (None, QuestionKind::ConfirmPlan, Some(plan)) => Step::Plan { plan, question },
                (None, _, _) => Step::Question(question),
            };
        }
        None => {}
    }
    if let Some(prompt) = &state.prompt {
        return Step::Prompt(prompt);
    }
    if state.plan.is_none() {
        Step::Starting
    } else {
        Step::Working
    }
}

/// The title the right side carries for a step that has one of the sheet's
/// own. Questions and the recovery words carry setup's titles instead.
pub fn title(step: &Step<'_>) -> Option<String> {
    Some(match step {
        Step::Starting | Step::Working | Step::Prompt(_) => WORKING.into(),
        Step::Stopping => STOPPING.into(),
        Step::Done => DONE.into(),
        Step::OperatorPromptDone(_) => operator_prompt::DONE_TITLE.into(),
        Step::OperatorPromptLimited(_) => return None,
        // An older version of a part to update is still there.
        Step::PartFailed(part) if part.plan.action == Action::Update => {
            format!("{} wasn’t updated", part.plan.name)
        }
        Step::PartFailed(part) => format!("{} wasn’t set up", part.plan.name),
        Step::Stopped => STOPPED.into(),
        Step::NothingChanged => NOTHING_CHANGED.into(),
        Step::Refused(_) | Step::CantRun(_) => DIDNT_RUN.into(),
        Step::Unfinished => DIDNT_FINISH.into(),
        Step::NoResult => NO_RESULT.into(),
        Step::TooOld => TOO_OLD.into(),
        Step::Plan { question, .. }
        | Step::Question(question)
        | Step::Checklist(question)
        | Step::Unanswerable(question) => question.title.clone(),
        Step::Words(request) => request.title.clone(),
    })
}

/// What a press on one of the sheet's buttons, or its key, does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Act {
    /// Answers the open question with this choice; none leaves it.
    Answer(Option<usize>),
    /// Answers the question with the choice the keyboard is on.
    AnswerPicked,
    /// Sends the checklist's ticked parts.
    SendTicked,
    /// Leaves the checklist, as Escape does in a terminal.
    LeaveChecklist,
    /// Sends the typed recovery words.
    SendWords,
    /// Skips the recovery words.
    SkipWords,
    /// Stops setup, after a hold.
    Stop,
    /// Starts the same setup again.
    TryAgain,
    /// Opens the Alfonso this setup run installed.
    OpenApp,
    /// Starts another setup than the one shown.
    Start(Entry),
    OpenLog,
    Close,
    /// Puts the command an administrator can run on the clipboard. Never runs it.
    CopyCommand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weight {
    Plain,
    PlainDanger,
    Primary,
    Danger,
    /// The primary button while what it sends is not complete yet.
    Waiting,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Button {
    pub label: String,
    pub act: Act,
    pub weight: Weight,
}

fn button(label: impl Into<String>, act: Act, weight: Weight) -> Button {
    Button {
        label: label.into(),
        act,
        weight,
    }
}

/// The foot: its buttons in drawing order, what Return and Escape do, and
/// the key hints beside them.
#[derive(Debug, PartialEq, Eq)]
pub struct Foot {
    pub buttons: Vec<Button>,
    pub hints: Vec<(&'static [&'static str], String)>,
    pub escape: (String, Act),
}

impl Foot {
    /// A one-choice question names Escape only if it offers a different way
    /// to leave. Escape still sends the stream's leave answer when the two
    /// labels match.
    pub fn escape_hint(&self, step: &Step<'_>) -> Option<&str> {
        if let Step::Question(question) = step
            && let Some(choice) = only_choice(question)
            && !distinct_leave(question, choice)
        {
            return None;
        }
        Some(&self.escape.0)
    }

    /// The foot while a pressed Try again, or another button that starts
    /// setup, waits for the last setup run to stop: that button shows it is
    /// waiting, and Return no longer names it.
    pub fn waiting_for_restart(mut self) -> Self {
        let starts = |act: &Act| matches!(act, Act::TryAgain | Act::Start(_));
        if let Some(retry) = self.buttons.iter_mut().find(|b| starts(&b.act)) {
            retry.weight = Weight::Waiting;
        } else {
            self.buttons
                .push(button(TRY_AGAIN, Act::TryAgain, Weight::Waiting));
        }
        self.hints.retain(|(keys, _)| *keys != ["Return"]);
        self
    }
}

fn only_choice(question: &Question) -> Option<&Choice> {
    match question.choices.as_slice() {
        [choice] => Some(choice),
        _ => None,
    }
}

fn distinct_leave(question: &Question, choice: &Choice) -> bool {
    question
        .leave
        .as_deref()
        .is_some_and(|label| label != choice.label)
}

/// A choice that needs no selection goes straight in the foot.
pub fn radio_choices(question: &Question) -> &[Choice] {
    if only_choice(question).is_some() {
        &[]
    } else {
        &question.choices
    }
}

/// `words_ready` says whether every recovery word has been typed; `log`
/// whether setup named its log.
pub fn foot(step: &Step<'_>, words_ready: bool, log: bool) -> Foot {
    let close = || (CLOSE.to_owned(), Act::Close);
    let return_hint = |label: &str| (&["Return"][..], label.to_owned());
    let leave = |question: &Question, act: Act| {
        question
            .leave
            .clone()
            .map_or_else(close, |label| (label, act))
    };
    let log_button = log.then(|| button(OPEN_LOG, Act::OpenLog, Weight::Plain));
    match step {
        Step::Plan { question, .. } => {
            // The recommended choice goes last, filled, as a dialog's main
            // button does; the others stand before it.
            let recommended = question.selected.unwrap_or(0);
            let mut order: Vec<usize> = (0..question.choices.len())
                .filter(|&i| i != recommended)
                .collect();
            if recommended < question.choices.len() {
                order.push(recommended);
            }
            let buttons: Vec<Button> = order
                .into_iter()
                .map(|i| {
                    let choice = &question.choices[i];
                    button(
                        choice.label.clone(),
                        Act::Answer(Some(i)),
                        choice_weight(choice, i == recommended),
                    )
                })
                .collect();
            let go = buttons.last().map(|b| b.label.clone()).unwrap_or_default();
            Foot {
                hints: vec![return_hint(&go)],
                escape: leave(question, Act::Answer(None)),
                buttons,
            }
        }
        Step::Question(question) => {
            let escape = leave(question, Act::Answer(None));
            let choice = only_choice(question);
            let mut buttons = Vec::new();
            if escape.1 != Act::Close
                && choice.is_none_or(|choice| distinct_leave(question, choice))
            {
                buttons.push(button(escape.0.clone(), escape.1.clone(), Weight::Plain));
            }
            let label = choice.map_or(CONTINUE, |choice| choice.label.as_str());
            buttons.push(button(label, Act::AnswerPicked, Weight::Primary));
            let mut hints = Vec::new();
            if choice.is_none() {
                hints.push((&["↑", "↓"][..], CHOOSE.into()));
            }
            hints.push(return_hint(label));
            Foot {
                buttons,
                hints,
                escape,
            }
        }
        Step::Checklist(question) => {
            let escape = leave(question, Act::LeaveChecklist);
            let mut buttons = Vec::new();
            if escape.1 != Act::Close {
                buttons.push(button(escape.0.clone(), escape.1.clone(), Weight::Plain));
            }
            buttons.push(button(CONTINUE, Act::SendTicked, Weight::Primary));
            Foot {
                buttons,
                hints: vec![(&["↑", "↓"], CHOOSE.into()), return_hint(CONTINUE)],
                escape,
            }
        }
        Step::Unanswerable(question) => {
            let label = question.leave.clone().unwrap_or_else(|| CONTINUE.into());
            Foot {
                buttons: vec![button(label.clone(), Act::Answer(None), Weight::Primary)],
                hints: vec![return_hint(&label)],
                escape: (label, Act::Answer(None)),
            }
        }
        Step::Words(_) => Foot {
            buttons: vec![
                button(SKIP_WORDS, Act::SkipWords, Weight::Plain),
                button(
                    CONTINUE,
                    Act::SendWords,
                    if words_ready {
                        Weight::Primary
                    } else {
                        Weight::Waiting
                    },
                ),
            ],
            hints: vec![(&["Tab"], NEXT_WORD.into()), return_hint(CONTINUE)],
            escape: (SKIP_WORDS.into(), Act::SkipWords),
        },
        Step::Starting | Step::Working | Step::Prompt(_) => Foot {
            buttons: vec![button(STOP, Act::Stop, Weight::PlainDanger)],
            hints: Vec::new(),
            escape: (STOP.into(), Act::Stop),
        },
        Step::Stopping => Foot {
            buttons: Vec::new(),
            hints: Vec::new(),
            escape: close(),
        },
        Step::Done | Step::NothingChanged | Step::TooOld => Foot {
            buttons: vec![button(CLOSE, Act::Close, Weight::Primary)],
            hints: vec![return_hint(CLOSE)],
            escape: close(),
        },
        Step::OperatorPromptDone(_) => Foot {
            buttons: vec![button(
                operator_prompt::DONE_BUTTON,
                Act::Close,
                Weight::Primary,
            )],
            hints: vec![return_hint(operator_prompt::DONE_BUTTON)],
            escape: close(),
        },
        Step::OperatorPromptLimited(_) => Foot {
            buttons: vec![button(CLOSE, Act::Close, Weight::Primary)],
            hints: vec![return_hint(CLOSE)],
            escape: close(),
        },
        Step::NoResult => Foot {
            buttons: log_button
                .into_iter()
                .chain([button(CLOSE, Act::Close, Weight::Primary)])
                .collect(),
            hints: vec![return_hint(CLOSE)],
            escape: close(),
        },
        Step::PartFailed(_) | Step::Unfinished => Foot {
            buttons: log_button
                .into_iter()
                .chain([button(TRY_AGAIN, Act::TryAgain, Weight::Primary)])
                .collect(),
            hints: vec![return_hint(TRY_AGAIN)],
            escape: close(),
        },
        Step::Stopped => Foot {
            buttons: vec![
                button(CLOSE, Act::Close, Weight::Plain),
                button(GO_ON, Act::TryAgain, Weight::Primary),
            ],
            hints: vec![return_hint(GO_ON)],
            escape: close(),
        },
        Step::CantRun(_) => Foot {
            buttons: vec![
                button(CLOSE, Act::Close, Weight::Plain),
                button(TRY_AGAIN, Act::TryAgain, Weight::Primary),
            ],
            hints: vec![return_hint(TRY_AGAIN)],
            escape: close(),
        },
        Step::Refused(error) => {
            if error.retry == Some(true) {
                Foot {
                    buttons: vec![
                        button(CLOSE, Act::Close, Weight::Plain),
                        button(TRY_AGAIN, Act::TryAgain, Weight::Primary),
                    ],
                    hints: vec![return_hint(TRY_AGAIN)],
                    escape: close(),
                }
            } else {
                Foot {
                    buttons: vec![button(CLOSE, Act::Close, Weight::Primary)],
                    hints: vec![return_hint(CLOSE)],
                    escape: close(),
                }
            }
        }
    }
}

fn choice_weight(choice: &Choice, main: bool) -> Weight {
    match (choice.tone.is_some(), main) {
        (true, true) => Weight::Danger,
        (true, false) => Weight::PlainDanger,
        (false, true) => Weight::Primary,
        (false, false) => Weight::Plain,
    }
}

/// The operations the sheet's presses name to the input gate. `run`
/// numbers the setup run the sheet shows, so a press meant for one run
/// never answers another.
pub mod operation {
    use super::*;
    use crate::setup::Id;

    pub const START: &str = "setup.start";
    pub const ANSWER: &str = "setup.answer";
    pub const WORDS: &str = "setup.words";
    pub const STOP: &str = "setup.stop";

    /// Starting setup from one of Settings' rows, from Alfonso Setup's
    /// pages, or by Try again.
    pub fn start(entry: Entry) -> Operation {
        Operation {
            kind: START,
            target: entry.name().into(),
            choice: String::new(),
        }
    }

    /// An answer to question `id`, by the words of what was pressed.
    pub fn answer(run: u64, id: &Id, choice: &str) -> Operation {
        Operation {
            kind: ANSWER,
            target: format!("{run}:{id}"),
            choice: choice.into(),
        }
    }

    /// Sending or skipping the recovery words. The words themselves are
    /// never part of an operation, which the gate's refusals log.
    pub fn words(run: u64, id: &Id, send: bool) -> Operation {
        Operation {
            kind: WORDS,
            target: format!("{run}:{id}"),
            choice: if send { "send" } else { "skip" }.into(),
        }
    }

    pub fn stop(run: u64) -> Operation {
        Operation {
            kind: STOP,
            target: run.to_string(),
            choice: "stop".into(),
        }
    }
}

/// The parts ticked on a checklist question, kept closed under what each
/// part needs: ticking a part ticks what it needs, and unticking a part
/// unticks what needs it. A row setup locks stays ticked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checklist {
    ticked: Vec<bool>,
}

impl Checklist {
    /// Starts from the ticks setup gives each row, never from what is
    /// installed: a part installed now whose need isn't starts with that
    /// need ticked.
    pub fn new(question: &Question) -> Self {
        Self {
            ticked: question
                .choices
                .iter()
                .map(|choice| choice.ticked || choice.locked)
                .collect(),
        }
    }

    pub fn is_ticked(&self, row: usize) -> bool {
        self.ticked.get(row).copied().unwrap_or(false)
    }

    /// The ticked rows' indexes, as the answer names them.
    pub fn ticked(&self) -> Vec<usize> {
        (0..self.ticked.len()).filter(|&i| self.ticked[i]).collect()
    }

    /// Ticks or unticks `row`. Returns whether anything changed: unticking
    /// is refused when the row, or a ticked row that needs it, is locked.
    pub fn toggle(&mut self, question: &Question, row: usize) -> bool {
        let choices = &question.choices;
        if row >= choices.len() || self.ticked.len() != choices.len() {
            return false;
        }
        if self.ticked[row] {
            // Everything ticked that needs this row, directly or not.
            let mut gone = vec![false; choices.len()];
            gone[row] = true;
            let mut grew = true;
            while grew {
                grew = false;
                for (i, choice) in choices.iter().enumerate() {
                    if self.ticked[i]
                        && !gone[i]
                        && choice
                            .requires
                            .iter()
                            .any(|&need| gone.get(need) == Some(&true))
                    {
                        gone[i] = true;
                        grew = true;
                    }
                }
            }
            if (0..choices.len()).any(|i| gone[i] && choices[i].locked) {
                return false;
            }
            for (i, out) in gone.into_iter().enumerate() {
                if out {
                    self.ticked[i] = false;
                }
            }
        } else {
            let mut stack = vec![row];
            while let Some(i) = stack.pop() {
                if i < choices.len() && !self.ticked[i] {
                    self.ticked[i] = true;
                    stack.extend(choices[i].requires.iter().copied());
                }
            }
        }
        true
    }

    /// Why an unlocked row is ticked when another ticked row needs it:
    /// "Needed by Model Runner". None for any other row.
    pub fn needed_by(&self, question: &Question, row: usize) -> Option<String> {
        let this = question.choices.get(row)?;
        if !self.is_ticked(row) || this.locked {
            return None;
        }
        let (_, by) = question.choices.iter().enumerate().find(|(i, choice)| {
            *i != row && self.is_ticked(*i) && choice.requires.contains(&row)
        })?;
        Some(format!("Needed by {}", part_name(&by.label)))
    }
}

/// The name of the part `label` stands for in the checklist. Setup writes a
/// module's id after its name, "Usage Limits (insula)", for a person who works
/// in a terminal and types it there. Here the id is left out, as on every
/// other page. A module this app doesn't know keeps what setup wrote.
pub fn part_name(label: &str) -> &str {
    label
        .strip_suffix(')')
        .and_then(|label| label.rsplit_once(" ("))
        .filter(|(_, id)| *id == "subconscious" || module_names::plain(id).is_some())
        .map_or(label, |(name, _)| name)
}
