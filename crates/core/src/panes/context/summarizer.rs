//! What the app says of a chat's summarizer, in the three places that
//! show it: the "Summarize history" sheet, a line under the Context pane's
//! meter, and a few words in the chat's message box, after the model, whose
//! whole sentence is their spoken label and tooltip.
//!
//! Magic Context's summarizer turns a chat's older messages into summaries
//! over several model runs. It works by itself as a chat grows, and runs on
//! the whole history when the person asks with "Summarize history" (its
//! `wrapup` command), which Magic Context accepts at once and carries out
//! over minutes. Only the known no-model cause carries Magic Context's own
//! explanation; other failures keep the app's ordinary wording.
//!
//! Times are said as a message's time is, by [`written_at`], on the model's
//! clock. A changed spending approval has a pause but no scheduled retry.
//! Other timed pauses follow a failed run. No line counts down to it or turns
//! into "summarizing" when it passes: the line keeps saying when it tries
//! again until Magic Context says it runs. A pause with no time is not a
//! failure, as after Magic Context restarted: summarizing carries on with the
//! chat's next message, and the words say so.

use crate::clock::Zone;
use crate::model::{number, written_at};
use crate::wire::commands::AttemptState;
use crate::wire::summarizer::{Cause, Ended, How, State, StopReason, Summarizer, WaitOn, Wrapup};

pub const NO_MODEL: &str = "No model for summaries";
pub const MODEL_ROUTING: &str = crate::panes::empty_models::Open::Routing.label();
/// What to do, for when AI Model Routing gave no sentence of its own.
const CHOOSE_ONE: &str = "Choose a model for summaries in the settings of AI Model Routing.";

/// What to show below the headline when summarizing has no model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoModel {
    pub tone: Tone,
    pub message: String,
    pub retry: Option<String>,
}

pub fn no_model(summarizer: &Summarizer, now: i64, zone: Zone) -> Option<NoModel> {
    let Cause::NoModel { message } = summarizer.cause.as_ref()? else {
        return None;
    };
    let (tone, until) = match summarizer.state {
        State::Waiting { until_ms, .. } => (Tone::Wait, until_ms),
        State::Paused { until_ms } => (Tone::Fail, until_ms),
        _ => return None,
    };
    Some(NoModel {
        tone,
        message: message.clone().unwrap_or_else(|| CHOOSE_ONE.into()),
        retry: until.map(|ms| format!("Tries again at {}", written_at(ms, now, zone))),
    })
}

/// How a line looks: its mark and its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    /// Summarizing now: a quiet circle.
    Run,
    /// Waiting on something outside Magic Context, paused until the chat's
    /// next message, or a run that stopped short: a clock, in warning colour.
    Wait,
    /// Paused after a failed run, until a retry: an alert, in danger colour.
    Fail,
    /// A "Summarize history" run finished: a check, in success colour.
    Done,
}

/// The Context pane's line under its meter.
#[derive(Clone, Debug, PartialEq)]
pub struct PaneLine {
    pub tone: Tone,
    pub words: String,
    /// At the line's end: how far a run has got, or how many messages wait.
    pub count: Option<String>,
    /// How much of a "Summarize history" run is done, from 0 to 1, for a bar.
    pub share: Option<f32>,
    /// A second, quieter line.
    pub sub: Option<String>,
    pub no_model: Option<NoModel>,
}

/// The chat's line: its whole sentence ([`chat_line`]), or the few words the
/// message box has room for ([`box_line`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    pub tone: Tone,
    pub words: String,
}

/// What the "Summarize history" sheet shows in place of "Done" once its run
/// is accepted.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    pub tone: Tone,
    pub head: String,
    /// At the head's end: how far the run has got, or how many model runs it took.
    pub count: Option<String>,
    pub share: Option<f32>,
    pub line: Option<String>,
    pub no_model: Option<NoModel>,
    /// The summarizer still works on, so closing the sheet is worth a word.
    pub goes_on: bool,
}

/// The notice the "Summarize history" sheet shows before its run when the
/// summarizer already works on the chat.
pub const ALREADY: &str = "Magic Context is already summarizing this chat";
pub const JOINS: &str = "A run you start now joins the one in progress.";

const SEVERAL_RUNS: &str =
    "Magic Context writes the summaries over several model runs, a few minutes in all.";

/// A pause with no retry time, in the Context pane and the chat: no run is
/// failing, and summarizing goes on with the chat's next message.
const PAUSED: &str = "Summarizing history is paused. It carries on with the next message.";
/// The same, as the "Summarize history" sheet heads it.
const SHEET_PAUSED: &str = "Summarizing is paused. It carries on with the next message.";

/// Whether `module`'s command `id` is "Summarize history", the one command
/// whose progress the summarizer read reports.
pub fn summarizes_history(module: &str, id: &str) -> bool {
    module == "magic-context" && id == "wrapup"
}

/// Whether the summarizer works on the chat with no "Summarize history" run
/// of its own in progress, so a run started now joins what is going on.
pub fn already_summarizing(summarizer: &Summarizer) -> bool {
    matches!(phase(summarizer, None), Phase::Going(_, None))
}

/// When the ended "Summarize history" run the read holds started, if it
/// holds one. Kept when the person starts a new run, so that the old run's
/// result is not taken for the new one's before Magic Context answers again.
pub fn ended_run(summarizer: &Summarizer) -> Option<i64> {
    summarizer
        .wrapup
        .as_ref()
        .filter(|wrapup| wrapup.ended.is_some())
        .map(|wrapup| wrapup.started_ms)
}

/// What the summarizer is doing, as all three places tell it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase<'a> {
    /// It runs, waits or is paused, on a "Summarize history" run if one is
    /// in progress.
    Going(Going, Option<&'a Wrapup>),
    /// A "Summarize history" run has ended and nothing else runs.
    Ended(&'a Wrapup, Ended),
    /// Nothing to tell.
    Quiet,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Going {
    Running,
    Waiting { on: WaitOn, until_ms: Option<i64> },
    SpendingChanged,
    Paused { until_ms: Option<i64> },
}

const COST_CHANGED: &str = "Summary paused · spending approval changed";
const NEXT_COST: &str =
    "The previous approval no longer applies. The next summary will check the current cost.";

/// `skip` is the start of an ended run to leave out, as one that ended
/// before the sheet's own run was accepted.
fn phase(summarizer: &Summarizer, skip: Option<i64>) -> Phase<'_> {
    let wrapup = summarizer
        .wrapup
        .as_ref()
        .filter(|wrapup| wrapup.ended.is_none() || Some(wrapup.started_ms) != skip);
    // A pause stays a pause whatever the clock says: only Magic Context
    // says when the summarizer runs again.
    let going = match summarizer.state {
        State::Running => Some(Going::Running),
        State::Waiting { on, until_ms } => Some(Going::Waiting { on, until_ms }),
        State::Paused { .. } if summarizer.cause == Some(Cause::SpendingPlacementChanged) => {
            Some(Going::SpendingChanged)
        }
        State::Paused { until_ms } => Some(Going::Paused { until_ms }),
        State::Idle | State::Other => None,
    };
    match (going, wrapup) {
        (Some(going), Some(wrapup)) if wrapup.ended.is_none() => Phase::Going(going, Some(wrapup)),
        // The summarizer works on by itself after a run that ended: that is
        // the news, not the ended run.
        (Some(going), _) => Phase::Going(going, None),
        // A run that has not ended goes on, whatever the state says between
        // its model runs or in a word newer than this app.
        (None, Some(wrapup)) => match wrapup.ended {
            None => Phase::Going(Going::Running, Some(wrapup)),
            Some(ended) => Phase::Ended(wrapup, ended),
        },
        (None, None) => Phase::Quiet,
    }
}

/// "340 of 880".
fn done_of(wrapup: &Wrapup) -> String {
    format!(
        "{} of {}",
        number(wrapup.done_messages as f64),
        number(wrapup.total_messages as f64)
    )
}

fn share(wrapup: &Wrapup) -> f32 {
    if wrapup.total_messages == 0 {
        return 1.;
    }
    (wrapup.done_messages as f64 / wrapup.total_messages as f64).clamp(0., 1.) as f32
}

fn messages(n: u64) -> String {
    match n {
        1 => "1 message".into(),
        n => format!("{} messages", number(n as f64)),
    }
}

/// "36 messages wait".
fn wait(n: u64) -> String {
    let verb = if n == 1 { "waits" } else { "wait" };
    format!("{} {verb}", messages(n))
}

fn runs(n: u64) -> String {
    match n {
        1 => "1 run".into(),
        n => format!("{} runs", number(n as f64)),
    }
}

/// The model run working now: the runs that published summaries, and this one.
fn run_now(wrapup: &Wrapup) -> u64 {
    wrapup.runs_done + 1
}

fn stop_reason(how: How) -> Option<&'static str> {
    match how {
        How::Stopped(Some(StopReason::HistoryChanged)) => {
            Some("The chat’s history changed while it ran.")
        }
        // The app has no words for this reason yet, so the run reads as
        // plainly stopped, as Magic Context asks for a reason not worded.
        How::Stopped(Some(StopReason::SummarizerOff)) => None,
        How::Stopped(None) | How::Finished => None,
    }
}

/// The line under the Context pane's meter, or none while nothing goes on.
pub fn pane_line(summarizer: &Summarizer, now: i64, zone: Zone) -> Option<PaneLine> {
    let at = |ms| written_at(ms, now, zone);
    let count = |wrapup: Option<&Wrapup>| {
        wrapup.map(done_of).or_else(|| {
            summarizer
                .unsummarized_messages
                .map(|n| format!("{} waiting", number(n as f64)))
        })
    };
    if let Some(no_model) = no_model(summarizer, now, zone)
        && let Phase::Going(_, wrapup) = phase(summarizer, None)
    {
        return Some(PaneLine {
            tone: no_model.tone,
            words: NO_MODEL.into(),
            // Nothing runs, so this says what waits and not how far a run got.
            count: match wrapup {
                Some(wrapup) => Some(done_of(wrapup)),
                None => summarizer.unsummarized_messages.map(wait),
            },
            share: wrapup.map(share),
            sub: None,
            no_model: Some(no_model),
        });
    }
    Some(match phase(summarizer, None) {
        Phase::Going(Going::Running, wrapup) => PaneLine {
            tone: Tone::Run,
            words: "Summarizing history".into(),
            count: count(wrapup),
            share: wrapup.map(share),
            sub: wrapup.map(|w| format!("Started {} · run {}", at(w.started_ms), run_now(w))),
            no_model: None,
        },
        Phase::Going(Going::SpendingChanged, wrapup) => PaneLine {
            tone: Tone::Wait,
            words: COST_CHANGED.into(),
            count: count(wrapup),
            share: wrapup.map(share),
            sub: Some(NEXT_COST.into()),
            no_model: None,
        },
        Phase::Going(Going::Waiting { on, until_ms }, wrapup) => PaneLine {
            tone: Tone::Wait,
            words: match (on, until_ms) {
                (WaitOn::Account, Some(until)) => {
                    format!("Summarizing history waits until {}", at(until))
                }
                (WaitOn::Account, None) => {
                    "Summarizing history · waits for an account’s limit".into()
                }
                (WaitOn::Person, _) => "Summarizing history · waits for an account sign-in".into(),
                // A model is usually free within seconds, so its time would only flicker.
                (WaitOn::Capacity, _) => {
                    "Summarizing history · waits for a model to be free".into()
                }
                (WaitOn::Other, _) => "Summarizing history · waiting".into(),
            },
            count: count(wrapup),
            share: wrapup.map(share),
            sub: None,
            no_model: None,
        },
        Phase::Going(
            Going::Paused {
                until_ms: Some(until),
            },
            wrapup,
        ) => PaneLine {
            tone: Tone::Fail,
            words: "Summarizing history paused after a failed run".into(),
            count: count(wrapup),
            share: wrapup.map(share),
            sub: Some(format!("Tries again at {}", at(until))),
            no_model: None,
        },
        Phase::Going(Going::Paused { until_ms: None }, wrapup) => PaneLine {
            tone: Tone::Wait,
            words: PAUSED.into(),
            count: count(wrapup),
            share: wrapup.map(share),
            sub: None,
            no_model: None,
        },
        Phase::Ended(wrapup, Ended { how, at_ms }) => match how {
            How::Finished => PaneLine {
                tone: Tone::Done,
                words: format!("History summarized at {}", at(at_ms)),
                count: Some(messages(wrapup.done_messages)),
                share: None,
                sub: Some("The summaries replace them at the next request.".into()),
                no_model: None,
            },
            How::Stopped(_) => PaneLine {
                tone: Tone::Wait,
                words: format!("Summarizing history stopped at {}", at(at_ms)),
                count: Some(done_of(wrapup)),
                share: None,
                sub: stop_reason(how).map(str::to_owned),
                no_model: None,
            },
        },
        Phase::Quiet => return None,
    })
}

/// Whether the chat has a line for `summarizer`: while it runs, waits or is
/// paused. Asked before the line's words, which need the clock: a chat with
/// no line has no reason to be drawn again as the clock moves.
pub fn stands_in_chat(summarizer: &Summarizer) -> bool {
    matches!(phase(summarizer, None), Phase::Going(..))
}

/// The chat's line as a whole sentence, while the summarizer runs, waits or
/// is paused: the spoken label and tooltip of [`box_line`]'s words. A run
/// that has ended has no line in the chat.
pub fn chat_line(summarizer: &Summarizer, now: i64, zone: Zone) -> Option<ChatLine> {
    if let Some(no_model) = no_model(summarizer, now, zone) {
        return Some(ChatLine {
            tone: no_model.tone,
            words: [
                Some(NO_MODEL),
                Some(no_model.message.as_str()),
                no_model.retry.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · "),
        });
    }
    let at = |ms| written_at(ms, now, zone);
    let with_count = |words: String, wrapup: Option<&Wrapup>| match wrapup {
        Some(wrapup) => format!("{words} · {}", done_of(wrapup)),
        None => words,
    };
    let (tone, words) = match phase(summarizer, None) {
        Phase::Going(Going::SpendingChanged, wrapup) => (
            Tone::Wait,
            with_count(format!("{COST_CHANGED}. {NEXT_COST}"), wrapup),
        ),
        Phase::Going(Going::Running, wrapup) => (
            Tone::Run,
            with_count("Magic Context is summarizing older messages".into(), wrapup),
        ),
        Phase::Going(Going::Waiting { on, until_ms }, wrapup) => (
            Tone::Wait,
            match (on, until_ms) {
                (WaitOn::Account, Some(until)) => with_count(
                    format!("Summarizing older messages waits until {}", at(until)),
                    wrapup,
                ),
                (WaitOn::Account, None) => {
                    "Summarizing history waits for an account’s limit.".into()
                }
                (WaitOn::Person, _) => "Summarizing history waits for an account sign-in.".into(),
                (WaitOn::Capacity, _) => "Summarizing history waits for a model to be free.".into(),
                (WaitOn::Other, _) => "Summarizing history · waiting".into(),
            },
        ),
        Phase::Going(
            Going::Paused {
                until_ms: Some(until),
            },
            _,
        ) => (
            Tone::Fail,
            format!(
                "Summarizing older messages paused after a failed run · tries again at {}",
                at(until)
            ),
        ),
        Phase::Going(Going::Paused { until_ms: None }, wrapup) => (
            Tone::Wait,
            match wrapup {
                // The run's count goes inside the sentence, as the phone says it.
                Some(wrapup) => format!(
                    "Summarizing history is paused at {}. It carries on with the next message.",
                    done_of(wrapup)
                ),
                None => PAUSED.into(),
            },
        ),
        Phase::Ended(..) | Phase::Quiet => return None,
    };
    Some(ChatLine { tone, words })
}

/// The chat's line in the few words the message box has room for, after
/// the model in its bottom row, with [`chat_line`]'s tone. Each says what
/// the whole sentence says: whether summarizing runs, waits on what, or
/// failed and when it tries again; the count of messages stands only with
/// a "Summarize history" run that is summarizing now. None when
/// [`chat_line`] is none.
pub fn box_line(summarizer: &Summarizer, now: i64, zone: Zone) -> Option<ChatLine> {
    if let Some(no_model) = no_model(summarizer, now, zone) {
        return Some(ChatLine {
            tone: no_model.tone,
            words: NO_MODEL.into(),
        });
    }
    let at = |ms| written_at(ms, now, zone);
    let (tone, words) = match phase(summarizer, None) {
        Phase::Going(Going::SpendingChanged, _) => (Tone::Wait, COST_CHANGED.into()),
        Phase::Going(Going::Running, Some(wrapup)) => {
            (Tone::Run, format!("Summarizing · {}", done_of(wrapup)))
        }
        Phase::Going(Going::Running, None) => (Tone::Run, "Summarizing older messages".into()),
        Phase::Going(Going::Waiting { on, until_ms }, _) => (
            Tone::Wait,
            match (on, until_ms) {
                (WaitOn::Account, Some(until)) => format!("Summarizing waits until {}", at(until)),
                (WaitOn::Account, None) => "Summarizing waits for an account’s limit".into(),
                (WaitOn::Person, _) => "Summarizing waits for a sign-in".into(),
                (WaitOn::Capacity, _) => "Summarizing waits for a free model".into(),
                (WaitOn::Other, _) => "Summarizing is waiting".into(),
            },
        ),
        Phase::Going(
            Going::Paused {
                until_ms: Some(until),
            },
            _,
        ) => (
            Tone::Fail,
            format!("Summarizing failed · tries again at {}", at(until)),
        ),
        Phase::Going(Going::Paused { until_ms: None }, _) => {
            (Tone::Wait, "Summarizing waits for your next message".into())
        }
        Phase::Ended(..) | Phase::Quiet => return None,
    };
    Some(ChatLine { tone, words })
}

/// What the "Summarize history" sheet shows after its run, `state`, was
/// accepted, in place of the "Done" every other command shows. None keeps
/// "Done": for another command or outcome, before the summarizer has been
/// read, and while the read tells of no run, as a Magic Context too old to
/// report one says nothing. `earlier` is [`ended_run`] as it was when the
/// run was sent.
pub fn after_run(
    (module, id): (&str, &str),
    state: Option<&AttemptState>,
    summarizer: Option<&Summarizer>,
    earlier: Option<i64>,
    now: i64,
    zone: Zone,
) -> Option<Progress> {
    let accepted =
        matches!(state, Some(AttemptState::Answered(reply)) if reply.outcome == "scheduled");
    if !accepted || !summarizes_history(module, id) {
        return None;
    }
    let summarizer = summarizer?;
    let at = |ms| written_at(ms, now, zone);
    let going = |tone, head: String, wrapup: Option<&Wrapup>, line: Option<String>| Progress {
        tone,
        head,
        count: wrapup.map(done_of),
        share: wrapup.map(share),
        line,
        no_model: None,
        goes_on: true,
    };
    if let Some(no_model) = no_model(summarizer, now, zone)
        && let Phase::Going(_, wrapup) = phase(summarizer, earlier)
    {
        let mut progress = going(no_model.tone, NO_MODEL.into(), wrapup, None);
        progress.no_model = Some(no_model);
        return Some(progress);
    }
    Some(match phase(summarizer, earlier) {
        Phase::Going(Going::SpendingChanged, wrapup) => Progress {
            goes_on: false,
            ..going(
                Tone::Wait,
                COST_CHANGED.into(),
                wrapup,
                Some(NEXT_COST.into()),
            )
        },
        Phase::Going(Going::Running, Some(wrapup)) => going(
            Tone::Run,
            format!(
                "Summarizing {} messages",
                number(wrapup.total_messages as f64)
            ),
            Some(wrapup),
            Some(format!("Run {}. {SEVERAL_RUNS}", run_now(wrapup))),
        ),
        Phase::Going(Going::Running, None) => going(
            Tone::Run,
            "Summarizing history".into(),
            None,
            Some(SEVERAL_RUNS.into()),
        ),
        Phase::Going(Going::Waiting { on, until_ms }, wrapup) => {
            let (head, line) = match (on, until_ms) {
                (WaitOn::Account, Some(until)) => (
                    format!("Waiting for the account until {}", at(until)),
                    Some("Summarizing goes on then by itself.".into()),
                ),
                (WaitOn::Account, None) => {
                    ("Waiting for an account’s limit to reset.".into(), None)
                }
                (WaitOn::Person, _) => {
                    ("Waiting for an account to be signed in again.".into(), None)
                }
                (WaitOn::Capacity, _) => ("Waiting for a model to be free.".into(), None),
                (WaitOn::Other, _) => ("Summarizing history · waiting".into(), None),
            };
            going(Tone::Wait, head, wrapup, line)
        }
        Phase::Going(
            Going::Paused {
                until_ms: Some(until),
            },
            wrapup,
        ) => going(
            Tone::Fail,
            "A summary run failed".into(),
            wrapup,
            Some(format!("Magic Context tries again at {}.", at(until))),
        ),
        Phase::Going(Going::Paused { until_ms: None }, wrapup) => {
            going(Tone::Wait, SHEET_PAUSED.into(), wrapup, None)
        }
        Phase::Ended(wrapup, Ended { how, at_ms }) => match how {
            How::Finished => Progress {
                tone: Tone::Done,
                head: format!("History summarized: {}", messages(wrapup.done_messages)),
                count: Some(runs(wrapup.runs_done)),
                share: None,
                line: Some(format!(
                    "{} to {}. The summaries replace those messages at the Fonso’s next request.",
                    at(wrapup.started_ms),
                    at(at_ms)
                )),
                goes_on: false,
                no_model: None,
            },
            How::Stopped(_) => Progress {
                tone: Tone::Wait,
                head: format!("Summarizing stopped at {}", at(at_ms)),
                count: Some(done_of(wrapup)),
                share: Some(share(wrapup)),
                line: stop_reason(how).map(str::to_owned),
                goes_on: false,
                no_model: None,
            },
        },
        Phase::Quiet => return None,
    })
}

#[cfg(test)]
mod tests;
