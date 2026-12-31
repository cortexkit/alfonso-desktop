//! A hire that failed at a step, followed by the fleet watch's own notices.

use serde_json::{Value, json};

use super::follow::{Follow, Heard};
use super::tests::{making, marks};
use super::*;
use crate::wire::hire::hire_reply;
use crate::wire::residence::{Residences, Update, notice_for_tests};

const AGENT: &str = "agent_00000004";
const DETAIL: &str = "The word-guard module didn’t answer in time.";

/// The fleet's rows, and a hire that waits for its answer or follows it.
struct Hiring {
    fleet: Residences,
    making: Making,
    follow: Option<Follow>,
}

impl Hiring {
    fn new() -> Self {
        Self {
            fleet: Residences::default(),
            making: making(Some("head")),
            follow: None,
        }
    }

    fn answer(&mut self, answer: Result<Hired, Failure>) {
        self.follow = Follow::after(&answer, None, |agent| self.fleet.start_news(agent));
        let request = self.making.request().clone();
        assert!(self.making.finish(&request, answer));
        self.hear();
    }

    fn fail(&mut self) {
        self.answer(failed("e", "note_failed", None));
    }

    /// The watch reports `row`, and the steps take what it says.
    fn watch(&mut self, kind: &str, rows: Value) -> Heard {
        let notice = json!({"kind": kind, "cursor": "e:1", "final": true, "agents": rows});
        let update = Update::Notice(notice_for_tests(notice.to_string().as_bytes()));
        let changes = self.fleet.apply(update);
        if let Some(follow) = &mut self.follow
            && changes.says_start(AGENT)
        {
            follow.told(self.fleet.start_news(AGENT));
        }
        self.hear()
    }

    fn hear(&mut self) -> Heard {
        match &self.follow {
            Some(follow) => self.making.hear(follow.agent(), follow.news()),
            None => Heard::Nothing,
        }
    }

    fn summary(&self) -> String {
        self.making.summary().unwrap()
    }
}

fn failed(step: &str, code: &str, detail: Option<&str>) -> Result<Hired, Failure> {
    let mut reply = json!({"result": {
        "agent_id": AGENT, "code": code, "state": "failed", "step": step,
    }});
    if let Some(detail) = detail {
        reply["result"]["detail"] = json!(detail);
    }
    hire_reply(Ok(reply.to_string().into_bytes()))
}

fn row(status: Value) -> Value {
    json!([{"agentId": AGENT, "activity": "idle", "status": status}])
}

fn retried(retrying: bool) -> Value {
    json!({"state": "failed", "code": "note_failed", "text": "Its first note didn’t arrive.",
        "retrying": retrying})
}

const STANDS: &str = "hiree has its chat, but doesn’t know yet who hired it.";
const TRIED_AGAIN: &str =
    "hiree has its chat, but doesn’t know yet who hired it. It’s tried again by itself.";
const NOTE_FAILED: [Mark; 5] = [Mark::Done, Mark::Done, Mark::Done, Mark::Failed, Mark::Open];

#[test]
fn a_step_tried_again_keeps_the_steps_and_says_so() {
    let mut hire = Hiring::new();
    hire.fail();
    assert_eq!(hire.summary(), STANDS);
    assert_eq!(hire.watch("resync", row(retried(true))), Heard::Changed);
    assert_eq!(hire.summary(), TRIED_AGAIN);
    assert_eq!(marks(&hire.making), NOTE_FAILED);
    assert_eq!(
        hire.making.steps()[3].note.as_deref(),
        Some("Its first note didn’t arrive.")
    );
    assert!(hire.making.can_retry(), "Try again stays");
    assert_eq!(
        hire.watch("changes", row(retried(true))),
        Heard::Nothing,
        "the same news changes nothing"
    );
    // Prefrontal gives up: as without any news.
    assert_eq!(hire.watch("changes", row(retried(false))), Heard::Changed);
    assert_eq!(hire.summary(), STANDS);
    assert!(hire.making.can_retry());

    // The watch can report the failure before the answer to the hire comes.
    let mut hire = Hiring::new();
    hire.watch("resync", row(retried(true)));
    hire.fail();
    assert_eq!(hire.summary(), TRIED_AGAIN);
}

#[test]
fn a_status_that_goes_away_after_the_answer_means_the_hire_went_through() {
    for gone in [
        json!([{"agentId": AGENT, "status": null}]),
        row(json!({"state": "running"})),
    ] {
        let mut hire = Hiring::new();
        hire.watch("resync", row(retried(true)));
        hire.fail();
        assert_eq!(hire.watch("changes", gone), Heard::Runs);
        let request = hire.making.request().clone();
        let started = Ok(Hired::Started {
            agent: AGENT.into(),
        });
        assert!(hire.making.finish(&request, started.clone()));
        assert_eq!(marks(&hire.making), [Mark::Done; 5]);
        assert_eq!(hire.summary(), "hiree is hired.");
        assert_eq!(hire.making.started(), Some(AGENT));
        assert!(!hire.making.can_retry() && !hire.making.listens());
        assert_eq!(hire.hear(), Heard::Nothing, "it is taken once");
        assert!(!hire.making.finish(&request, started));
    }
    // A whole new list, as after a lost connection, says it too.
    let mut hire = Hiring::new();
    hire.fail();
    hire.watch("resync", row(retried(true)));
    assert_eq!(hire.watch("resync", row(Value::Null)), Heard::Runs);
}

/// What the fleet said before the answer, a row that never had a status, a
/// row that isn't there and a status this app can't read are not a hire
/// that went through.
#[test]
fn only_a_status_cleared_after_the_answer_counts() {
    // Cleared before the answer: that was an earlier failure's.
    let mut hire = Hiring::new();
    hire.watch("resync", row(retried(true)));
    hire.watch("changes", json!([{"agentId": AGENT, "status": null}]));
    hire.fail();
    assert_eq!(hire.hear(), Heard::Nothing);
    assert_eq!(
        hire.watch("changes", json!([{"agentId": AGENT, "activity": "busy"}])),
        Heard::Nothing,
        "a change of another field says nothing of the start"
    );

    // The row comes only after the answer, first without a status.
    let mut hire = Hiring::new();
    hire.fail();
    assert_eq!(hire.watch("resync", json!([])), Heard::Nothing);
    assert_eq!(hire.watch("changes", row(Value::Null)), Heard::Nothing);
    assert_eq!(hire.watch("resync", row(Value::Null)), Heard::Nothing);
    assert_eq!(hire.summary(), STANDS);
    hire.watch("changes", row(retried(true)));
    assert_eq!(hire.summary(), TRIED_AGAIN);

    // A status this app can't read, and a row that left.
    assert_eq!(
        hire.watch("changes", row(json!({"state": "failed", "retrying": 3}))),
        Heard::Changed
    );
    assert_eq!(hire.summary(), STANDS);
    hire.watch("changes", row(retried(true)));
    assert_eq!(
        hire.watch("changes", json!([{"agentId": AGENT, "removed": true}])),
        Heard::Nothing
    );
    assert_eq!(hire.watch("resync", json!([])), Heard::Changed);
    assert_eq!(hire.summary(), STANDS);
}

#[test]
fn a_newer_answer_is_never_overridden_by_an_older_status() {
    let running = row(json!({"state": "running"}));
    let mut hire = Hiring::new();
    hire.fail();
    hire.watch("resync", row(retried(true)));
    // Try again is on its way: its answer decides.
    hire.making.resend();
    assert_eq!(hire.summary(), "Making hiree…");
    assert_eq!(hire.watch("changes", running.clone()), Heard::Nothing);
    assert_eq!(hire.making.state, State::Sending);
    // It failed too, after that news.
    hire.fail();
    assert_eq!(hire.hear(), Heard::Nothing);
    assert_eq!(hire.summary(), STANDS);

    // No answer came to it: how far it got isn't known.
    hire.making.resend();
    hire.answer(Err(Failure::Unanswered));
    assert_eq!(hire.watch("changes", running), Heard::Nothing);
    assert_eq!(hire.making.state, State::Lost);

    // Another Fonso's start says nothing of this one.
    hire.making.resend();
    hire.fail();
    let runs = crate::wire::start_status::StartNews::Runs;
    assert_eq!(hire.making.hear("agent_other", Some(&runs)), Heard::Nothing);
}

/// Prefrontal's sentence for the cause stands under the app's own words, for
/// the chat and the note.
#[test]
fn a_failed_chat_or_note_shows_the_cause_prefrontal_gives() {
    for (step, code, at, note) in [
        ("d", "start_failed", 2, "Its first chat didn’t start."),
        ("e", "note_failed", 3, "Its first note didn’t arrive."),
    ] {
        let mut hire = Hiring::new();
        hire.answer(failed(step, code, Some(DETAIL)));
        let line = &hire.making.steps()[at];
        assert_eq!(line.note.as_deref(), Some(note));
        assert_eq!(line.detail.as_deref(), Some(DETAIL));
        assert!(line.spoken().ends_with(&format!("{note} {DETAIL}")));
        let others = hire.making.steps();
        assert_eq!(
            others.iter().filter(|line| line.detail.is_some()).count(),
            1
        );
        for none in [None, Some("module_late")] {
            let mut hire = Hiring::new();
            hire.answer(failed(step, code, none));
            assert_eq!(hire.making.steps()[at].detail, None, "{none:?}");
        }
    }
    // As recorded: a module's hook held the first note up.
    let samples: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/hire-app-v1/samples.json"
    ))
    .unwrap();
    let recorded = &samples["hire-first-note-waits-for-module"]["reply"]["result"];
    let text = |member: &str| recorded[member].as_str().unwrap();
    let mut hire = Hiring::new();
    hire.answer(failed(text("step"), text("code"), Some(text("detail"))));
    let line = &hire.making.steps()[3];
    assert_eq!(
        line.detail.as_deref(),
        Some("The team-rules module didn't answer in time.")
    );
    let mut hire = Hiring::new();
    hire.answer(failed("c", "persona_failed", Some(DETAIL)));
    assert_eq!(hire.making.steps()[1].detail, None);
}
