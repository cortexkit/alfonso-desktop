//! Stop everything: ends an Alfonso's running turn and asks every tool
//! provider in its session's plan to stop or pause what it runs for that
//! session, such as shell commands, remote builds, workers and consults.
//! Only Occipital serves it, for sessions a runner hosts, as it serves Stop.
//!
//! The reply lists every provider the runner asked, with what each stopped,
//! paused, found already finished or couldn't stop, and names any provider
//! that didn't answer in time, offers no such stop or couldn't be reached.
//! So the app can say what may still be running and never claims everything
//! stopped on a partial answer. The runner keeps its first reply under the
//! request id, so asking again with the same id after a lost reply gets that
//! reply. Where it was interrupted before it had one to keep, it does the stop
//! then: so the repeat names the very run of the first one, and is no longer
//! asked once that run has ended (`Stop` in `alfonso_core::panes::stop_all`).

use serde::Deserialize;
use serde_json::Value;
use subc_client_rs::{CallError, SubcConsumer};

use super::transcript::Key;
use super::{Op, request};

/// What one item a provider or the runner was running became.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stopped,
    /// Held, and can be resumed later, as a worker or a consult.
    Paused,
    AlreadyFinished,
    /// Still running, with the provider's reason when it gave one.
    CouldNotStop(Option<String>),
    /// An outcome this app doesn't know; the item is shown by its label.
    Other(String),
}

/// One thing a provider or the runner ran for the session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    /// Such as `shell`, `remote_build`, `worker` or `consult`; providers may
    /// send other kinds too.
    pub kind: String,
    pub id: Option<String>,
    /// Short display text from the provider, never a command line.
    pub label: String,
    pub outcome: Outcome,
}

/// How one provider in the plan answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// It listed what it ran; `more` when it listed only some.
    Answered {
        items: Vec<Item>,
        more: bool,
    },
    /// No reply within the runner's 15-second budget.
    NoAnswer,
    /// It doesn't offer the operation.
    NotDeclared,
    Unreachable,
    Other(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// Its module id, such as `aft`.
    pub module: String,
    pub answer: Answer,
}

/// Occipital's answer to a stop of everything.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoppedAll {
    pub providers: Vec<Provider>,
    /// What the runner itself stopped, such as an open fork answer.
    pub runner: Vec<Item>,
}

/// Why the stop didn't succeed, in words. `maybe_sent` when the request may
/// have reached Occipital anyway: the same request, with its id and its run,
/// can then be asked again.
/// `unsupported` when the session's runner can't stop its tools' work, so
/// only Stop is left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StopAllFailed {
    pub reason: String,
    pub maybe_sent: bool,
    pub unsupported: bool,
}

#[derive(Deserialize)]
struct RawReply {
    providers: Vec<RawProvider>,
    runner: RawRunner,
}

#[derive(Deserialize)]
struct RawProvider {
    provider: String,
    outcome: String,
    items: Option<Vec<RawItem>>,
    /// The provider counts the items it left out. Absent means none.
    more: Option<u64>,
}

#[derive(Deserialize)]
struct RawRunner {
    items: Vec<RawItem>,
}

#[derive(Deserialize)]
struct RawItem {
    kind: String,
    id: Option<String>,
    label: String,
    outcome: String,
    reason: Option<String>,
}

fn item(raw: RawItem) -> Item {
    let outcome = match raw.outcome.as_str() {
        "stopped" => Outcome::Stopped,
        "paused" => Outcome::Paused,
        "already_finished" => Outcome::AlreadyFinished,
        "could_not_stop" => Outcome::CouldNotStop(raw.reason),
        other => Outcome::Other(other.to_string()),
    };
    Item {
        kind: raw.kind,
        id: raw.id,
        label: raw.label,
        outcome,
    }
}

/// The answer in a `session.stop_all` reply's success body.
pub fn reply(body: &[u8]) -> Result<StoppedAll, String> {
    let raw: RawReply = super::decode(body).map_err(|error| error.to_string())?;
    let providers = raw
        .providers
        .into_iter()
        .map(|p| Provider {
            answer: match p.outcome.as_str() {
                "answered" => Answer::Answered {
                    items: p.items.unwrap_or_default().into_iter().map(item).collect(),
                    more: p.more.unwrap_or_default() > 0,
                },
                "no_answer" => Answer::NoAnswer,
                "not_declared" => Answer::NotDeclared,
                "unreachable" => Answer::Unreachable,
                other => Answer::Other(other.to_string()),
            },
            module: p.provider,
        })
        .collect();
    Ok(StoppedAll {
        providers,
        runner: raw.runner.items.into_iter().map(item).collect(),
    })
}

/// How a line of the answer reads: done, held to resume, or possibly still
/// running.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Done,
    Paused,
    StillRunning,
}

/// A provider's module id as the person knows it.
fn provider_words(module: &str) -> String {
    match module {
        "cerebellum" => "Cerebellum".into(),
        other => super::notices::sender_words(other),
    }
}

impl StoppedAll {
    /// The answer as lines to show, what may still be running first.
    pub fn lines(&self) -> Vec<(Tone, String)> {
        let mut lines = Vec::new();
        let mut items: Vec<&Item> = self.runner.iter().collect();
        for provider in &self.providers {
            let name = provider_words(&provider.module);
            match &provider.answer {
                Answer::Answered { items: listed, more } => {
                    items.extend(listed);
                    if *more {
                        lines.push((
                            Tone::StillRunning,
                            format!("{name} listed only some of what it runs."),
                        ));
                    }
                }
                Answer::NoAnswer => lines.push((
                    Tone::StillRunning,
                    format!("{name} didn\u{2019}t answer in time, so what it runs may still be running."),
                )),
                Answer::NotDeclared => lines.push((
                    Tone::StillRunning,
                    format!("{name} can\u{2019}t be asked to stop its work, so it may still be running."),
                )),
                Answer::Unreachable => lines.push((
                    Tone::StillRunning,
                    format!("{name} couldn\u{2019}t be reached, so what it runs may still be running."),
                )),
                Answer::Other(outcome) => lines.push((
                    Tone::StillRunning,
                    format!("{name} answered \u{201c}{outcome}\u{201d}; what it runs may still be running."),
                )),
            }
        }
        for item in items {
            lines.push(match &item.outcome {
                Outcome::Stopped => (Tone::Done, format!("Stopped: {}", item.label)),
                Outcome::Paused => (
                    Tone::Paused,
                    format!("Paused, can be resumed: {}", item.label),
                ),
                Outcome::AlreadyFinished => {
                    (Tone::Done, format!("Had already finished: {}", item.label))
                }
                Outcome::CouldNotStop(reason) => (
                    Tone::StillRunning,
                    match reason {
                        // Prefrontal explains in a sentence; other providers
                        // send a code such as `process_not_found`.
                        Some(reason) if reason.contains(' ') => {
                            format!("Couldn\u{2019}t stop: {}. {reason}", item.label)
                        }
                        Some(reason) => format!(
                            "Couldn\u{2019}t stop: {} ({})",
                            item.label,
                            reason.replace('_', " ")
                        ),
                        None => format!("Couldn\u{2019}t stop: {}", item.label),
                    },
                ),
                Outcome::Other(outcome) => (
                    Tone::StillRunning,
                    format!("{}: {}", item.label, outcome.replace('_', " ")),
                ),
            });
        }
        // What may still be running leads, so it isn't missed.
        lines.sort_by_key(|(tone, _)| *tone != Tone::StillRunning);
        lines
    }

    /// Whether anything may still be running.
    pub fn complete(&self) -> bool {
        !self
            .lines()
            .iter()
            .any(|(tone, _)| *tone == Tone::StillRunning)
    }
}

/// The params of a stop of everything in `key`'s session, of its run
/// `run_id` when known, under `request_id`.
fn params(key: &Key, run_id: Option<&str>, request_id: &str) -> Value {
    let mut params = serde_json::json!({
        "clientRequestId": request_id,
        "harness": key.0,
        "session": key.1,
    });
    if let Some(run) = run_id {
        params["runId"] = run.into();
    }
    params
}

pub fn outcome(result: Result<Vec<u8>, CallError>) -> Result<StoppedAll, StopAllFailed> {
    let failed = |reason: String, maybe_sent: bool, unsupported: bool| {
        Err(StopAllFailed {
            reason,
            maybe_sent,
            unsupported,
        })
    };
    match result {
        Ok(bytes) => reply(&bytes).or_else(|error| {
            log_line!(
                "occipital {}: unreadable answer: {error}",
                Op::OccipitalStopAll.name()
            );
            failed("the answer could not be read".into(), true, false)
        }),
        Err(CallError::Module(refusal)) => {
            super::log_write_refusal("occipital", Op::OccipitalStopAll.name(), &refusal);
            let runner = refusal
                .detail
                .as_ref()
                .and_then(|d| d.get("runnerCode"))
                .and_then(Value::as_str);
            match refusal.code.as_str() {
                // This was an answer, not a lost reply. Nothing went to the
                // tools. Only the person can request another stop.
                "runner_refused" if runner == Some("stop_all_turn_not_ended") => failed(
                    "The reply didn’t end in time. No tools were asked to stop. Try again.".into(),
                    false,
                    false,
                ),
                // The runner may simply have lost track of the old turn.
                // A fresh hold targets what the person can see now.
                "runner_refused" if runner == Some("stop_all_superseded") => failed(
                    "That stop request is no longer valid. Hold to stop everything again.".into(),
                    false,
                    false,
                ),
                "unsupported" => failed(
                    "This Fonso\u{2019}s runner can\u{2019}t stop its tools\u{2019} work yet. \
                 Stop ends its reply."
                        .into(),
                    false,
                    true,
                ),
                // The Alfonso's runner refused the stop: the session's own
                // settings don't let this app interrupt it. Occipital only
                // passes the refusal on, so trying again changes nothing.
                "enqueue_not_authorized" => failed(
                    "This Fonso\u{2019}s runner refused the stop.".into(),
                    false,
                    false,
                ),
                "not_found" => failed(
                    concat!(
                        crate::module_name!(OCCIPITAL),
                        " no longer serves this Fonso\u{2019}s chat."
                    )
                    .into(),
                    false,
                    false,
                ),
                _ => failed(
                    super::refusal_words(
                        refusal.detail.as_ref(),
                        "Not stopped: this computer refused.",
                    )
                    .into(),
                    false,
                    false,
                ),
            }
        }
        Err(error) if super::maybe_sent(&error) => {
            log_line!("stop all: no answer came back: {error}");
            failed("No answer came back.".into(), true, false)
        }
        // Every other failure happened before the request left.
        Err(error) => failed(super::out_of_reach("occipital", &error), false, false),
    }
}

/// Asks Occipital to stop everything `key`'s Alfonso started, under
/// `request_id`, naming its running run when known so a late press never
/// ends the next turn. A failure is logged.
pub async fn send(
    consumer: &SubcConsumer,
    key: &Key,
    run_id: Option<&str>,
    request_id: &str,
) -> Result<StoppedAll, StopAllFailed> {
    send_using(key, run_id, request_id, |op, params| async move {
        let (target, identity, body) = request(op, &params);
        let options = subc_client_rs::CallOptions {
            // The runner gives its providers 15 s in all, then answers.
            timeout: std::time::Duration::from_secs(45),
            ..Default::default()
        };
        super::call(consumer, target, identity, body, options).await
    })
    .await
}

/// Sends a stop through a supplied sender and reads its answer.
pub async fn send_using<F, Fut>(
    key: &Key,
    run_id: Option<&str>,
    request_id: &str,
    send: F,
) -> Result<StoppedAll, StopAllFailed>
where
    F: FnOnce(Op, Value) -> Fut,
    Fut: std::future::Future<Output = Result<Vec<u8>, CallError>>,
{
    let result = outcome(send(Op::OccipitalStopAll, params(key, run_id, request_id)).await);
    if let Err(failed) = &result {
        log_line!("stop all {}: {}", key.1, failed.reason);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(name: &str) -> Value {
        serde_json::from_str(match name {
            "01-full.request" => fixture!("phone-reader-stop-all-v1/01-full.request.json"),
            "01-full" => fixture!("phone-reader-stop-all-v1/01-full.json"),
            "02-repeat.request" => fixture!("phone-reader-stop-all-v1/02-repeat.request.json"),
            "02-repeat" => fixture!("phone-reader-stop-all-v1/02-repeat.json"),
            "03-partial.request" => fixture!("phone-reader-stop-all-v1/03-partial.request.json"),
            "03-partial" => fixture!("phone-reader-stop-all-v1/03-partial.json"),
            "04-unsupported" => fixture!("phone-reader-stop-all-v1/04-unsupported.json"),
            "05-not-authorized" => fixture!("phone-reader-stop-all-v1/05-not-authorized.json"),
            other => panic!("no sample {other}"),
        })
        .unwrap()
    }

    /// The app's requests are Occipital's recorded ones, plus the harness the
    /// app names as it does for Stop; a run is named only when known.
    #[test]
    fn the_request_is_the_recorded_one() {
        let key: Key = ("opencode2".into(), "head-session".into());
        for (name, run, id) in [
            (
                "01-full.request",
                Some("run_7d2e"),
                "6a0e2f4c-1b3d-4e5f-8a9b-0c1d2e3f4a01",
            ),
            (
                "03-partial.request",
                None,
                "6a0e2f4c-1b3d-4e5f-8a9b-0c1d2e3f4a02",
            ),
        ] {
            let (target, _, body) = request(Op::OccipitalStopAll, &params(&key, run, id));
            let mut sent: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(sent["params"]["harness"], "opencode2");
            sent["params"].as_object_mut().unwrap().remove("harness");
            assert_eq!(sent, sample(name), "{name}");
            assert_eq!(
                format!("{target:?}"),
                format!("{:?}", Op::OccipitalStop.target())
            );
        }
    }

    /// A full answer reads every provider's items; a repeated id gets the
    /// same answer; nothing is left running.
    #[test]
    fn a_full_answer_says_what_stopped_and_what_paused() {
        let full = reply(&serde_json::to_vec(&sample("01-full")).unwrap()).unwrap();
        let repeat = reply(&serde_json::to_vec(&sample("02-repeat")).unwrap()).unwrap();
        assert_eq!(full, repeat, "a repeated id answers with the first reply");
        assert!(full.complete());
        let lines: Vec<String> = full.lines().into_iter().map(|(_, l)| l).collect();
        assert_eq!(
            lines,
            [
                "Stopped: cargo test (workspace)",
                "Stopped: Linux build, 8 vCPUs",
                "Paused, can be resumed: Fix the login retry",
                "Paused, can be resumed: Review the cache design",
                "Had already finished: Codemode program",
            ]
        );
    }

    #[test]
    fn a_count_of_unlisted_items_keeps_the_stop_partial() {
        let recorded =
            reply(fixture!("phone-stop-all-count-v2-pretag/01-count.json").as_bytes()).unwrap();
        assert!(
            matches!(&recorded.providers[0].answer, Answer::Answered { more: true, items } if items.len() == 3)
        );
        assert!(!recorded.complete());
        for count in [0_u64, 2, u64::MAX] {
            let mut answer = sample("01-full");
            answer["result"]["providers"][0]["more"] = count.into();
            let stopped = reply(&serde_json::to_vec(&answer).unwrap()).unwrap();
            assert_eq!(stopped.complete(), count == 0);
            let lines = stopped.lines();
            assert_eq!(lines.len(), 5 + usize::from(count > 0));
            if count > 0 {
                assert_eq!(lines[0].0, Tone::StillRunning);
                assert!(lines[0].1.contains("listed only some"));
            }
        }
    }

    #[test]
    fn a_turn_that_did_not_end_is_not_a_lost_reply() {
        let error =
            serde_json::from_str(fixture!("phone-stop-all-count-v2-pretag/02-retry.json")).unwrap();
        let failed = outcome(Err(CallError::Module(error))).unwrap_err();
        assert!(!failed.maybe_sent && !failed.unsupported);
        assert!(failed.reason.contains("No tools were asked to stop"));
    }

    #[test]
    fn a_superseded_request_needs_a_fresh_hold_not_a_replay() {
        let error = serde_json::from_str(fixture!(
            "phone-stop-all-count-v2-pretag/03-superseded.json"
        ))
        .unwrap();
        let failed = outcome(Err(CallError::Module(error))).unwrap_err();
        assert!(!failed.maybe_sent && !failed.unsupported);
        assert_eq!(
            failed.reason,
            "That stop request is no longer valid. Hold to stop everything again."
        );
    }

    /// A partial answer leads with what may still be running: an item a
    /// provider couldn't stop, a provider that didn't answer and one that
    /// offers no such stop. It never reads as complete.
    #[test]
    fn a_partial_answer_says_what_may_still_be_running() {
        let partial = reply(&serde_json::to_vec(&sample("03-partial")).unwrap()).unwrap();
        assert!(!partial.complete());
        let lines = partial.lines();
        let running: Vec<&str> = lines
            .iter()
            .filter(|(tone, _)| *tone == Tone::StillRunning)
            .map(|(_, l)| l.as_str())
            .collect();
        assert_eq!(
            running,
            [
                "Agent Coordination didn\u{2019}t answer in time, so what it runs may still be running.",
                "Cerebellum can\u{2019}t be asked to stop its work, so it may still be running.",
                "Couldn\u{2019}t stop: npm run watch (process not found)",
            ]
        );
        assert_eq!(
            lines.last().map(|(_, l)| l.as_str()),
            Some("Stopped: Open fork answer"),
            "the runner's own item is listed after what may still run"
        );
    }

    /// The app sees Agent Coordination’s items inside the runner’s answer,
    /// never as a direct response from the provider.
    fn coordination(recording: &str) -> StoppedAll {
        let core: Value = serde_json::from_str(recording).unwrap();
        let body = serde_json::json!({"result": {
            "providers": [{"provider": "prefrontal-core", "outcome": "answered",
                "items": core["items"]}],
            "runner": {"items": []},
        }});
        reply(&serde_json::to_vec(&body).unwrap()).unwrap()
    }

    #[test]
    fn stop_everything_distinguishes_stopped_sidekicks_from_paused_work() {
        for recording in [
            fixture!("core-stop-session-v1-0.1.2/reply.json"),
            fixture!("core-stop-session-v1-0.1.2/repeat.json"),
        ] {
            let answer = coordination(recording);
            assert!(answer.complete());
            assert_eq!(
                answer.lines(),
                [
                    (Tone::Done, "Stopped: Waiting room_wait call".to_owned()),
                    (
                        Tone::Paused,
                        "Paused, can be resumed: Spec campaign".to_owned()
                    ),
                    (
                        Tone::Paused,
                        "Paused, can be resumed: Athena consult".to_owned()
                    ),
                    (Tone::Done, "Stopped: Sidekick research".to_owned()),
                    (Tone::Paused, "Paused, can be resumed: Worker".to_owned()),
                ]
            );
        }
    }

    /// Older replies include whole sentences for work that could not be
    /// stopped. Those reasons still belong ahead of the successful items.
    #[test]
    fn core_s_items_read_in_words() {
        let answer = coordination(fixture!("core-stop-session-v1/reply.json"));
        assert!(!answer.complete());
        let lines: Vec<String> = answer.lines().into_iter().map(|(_, l)| l).collect();
        // Prefrontal's own words, apostrophe as it sent it.
        let keeps = "Pausing consults and campaigns isn't built yet, so this one keeps running.";
        assert_eq!(
            lines,
            [
                format!("Couldn\u{2019}t stop: Spec campaign. {keeps}"),
                format!("Couldn\u{2019}t stop: Spec campaign. {keeps}"),
                format!("Couldn\u{2019}t stop: Athena consult. {keeps}"),
                "Stopped: Waiting room_wait call".to_string(),
                "Stopped: Sidekick research".to_string(),
                "Paused, can be resumed: Worker".to_string(),
            ]
        );
    }

    /// A runner that can't stop its tools' work, and a plan that grants no
    /// interrupt, are said in words, neither as maybe sent.
    #[test]
    fn refusals_are_said_in_words() {
        let refusal = |name: &str| CallError::Module(serde_json::from_value(sample(name)).unwrap());
        let unsupported = outcome(Err(refusal("04-unsupported"))).unwrap_err();
        assert!(unsupported.unsupported && !unsupported.maybe_sent);
        let refused = outcome(Err(refusal("05-not-authorized"))).unwrap_err();
        // The sample's runner refused: the refusal is the runner's, never the
        // app's or Occipital's.
        assert_eq!(
            refused.reason,
            "This Fonso\u{2019}s runner refused the stop."
        );
        assert!(!refused.unsupported && !refused.maybe_sent);
    }
}
