//! The question against routing's recorded replies
//! (`fixtures/route-settings-page-v1.1/paid-choice.json`): when the page is
//! read, when the dialog may open by itself, and one answer call by call.

use std::cell::Cell;

use serde_json::{Value, json};

use super::super::save::{ApplyAnswer, PlanAnswer};
use super::*;
use crate::gate::Operation;
use crate::panes::settings::review::test_plans::{Synthetic, row};
use crate::panes::settings::routing_page::draft::{By, PageDraft};
use crate::wire::routing_page::{AskedChange, Change, page_reply};
use crate::wire::settings::{DraftKey, EditAction, Level, PlanView};

mod answers;
mod draft;
mod opens;
mod reads;

/// The recorded plan and the sign-in it holds.
const PLAN: &str = "example-ai";
const ACCOUNT: &str = "account-example-ai";
const DIGEST: &str = "sha256:planned";

fn reply(case: &str) -> Value {
    let cases: Value =
        serde_json::from_str(fixture!("route-settings-page-v1.1/paid-choice.json")).unwrap();
    cases[case]["reply"]["result"].clone()
}

fn decoded(reply: &Value) -> Page {
    page_reply(reply.to_string().as_bytes()).unwrap()
}

fn page(case: &str) -> Page {
    decoded(&reply(case))
}

/// The recorded reply with `value` at `pointer`.
fn with(case: &str, pointer: &str, value: Value) -> Page {
    let mut reply = reply(case);
    *reply.pointer_mut(pointer).expect(pointer) = value;
    decoded(&reply)
}

/// The settings after the recorded answer `case` was saved, as read anew.
fn saved_as(case: &str) -> Page {
    let mut reply = reply(case);
    reply["edits"] = json!([]);
    reply["base"] = json!({"generation": 22, "digest": "sha256:after"});
    reply.as_object_mut().unwrap().remove("changes");
    decoded(&reply)
}

/// The plan Subconscious makes for the recorded edits of `case`.
fn plan(case: &str) -> PlanView {
    let edit = &reply(case)["edits"][0];
    let rows = [row(
        "striatum",
        None,
        edit["path"].as_str().unwrap(),
        (None, "default"),
        (Some(edit["set"].clone()), "user"),
    )];
    Synthetic::for_key(&DraftKey::new("striatum", Level::User))
        .fields(json!(rows))
        .plan(DIGEST)
}

/// The question over a connection that a test answers, with its own clock.
struct Rig {
    question: Question,
    start: Instant,
    /// Seconds since `start`.
    clock: f32,
}

impl Rig {
    /// Connected, with routing serving its page, before any answer.
    fn new() -> Self {
        Self {
            question: Question::default(),
            start: Instant::now(),
            clock: 0.,
        }
    }

    /// The same once the page was read as `page` and the vault's list has
    /// one key.
    fn on(page: Page) -> Self {
        let mut rig = Self::new();
        let requests = rig.poll();
        let [Request::Keys { id: keys }, Request::Page { id, .. }] = requests[..] else {
            panic!("both are read once: {requests:?}");
        };
        assert!(rig.keys(keys, &["one"]));
        assert!(rig.page(id, Ok(page)));
        assert_eq!(rig.poll(), []);
        rig
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_secs_f32(self.clock)
    }

    fn turn(&mut self) -> Turn {
        let link = self.question.link;
        self.question.poll(self.now(), true, link, Some(true))
    }

    fn poll(&mut self) -> Vec<Request> {
        self.turn().requests
    }

    /// The one page read that is due now.
    fn read(&mut self) -> u64 {
        match self.poll()[..] {
            [
                Request::Page {
                    id,
                    query: PageQuery::Saved {},
                },
            ] => id,
            ref other => panic!("one read of the page: {other:?}"),
        }
    }

    fn page(&mut self, id: u64, reply: Result<Page, Failure>) -> bool {
        let now = self.now();
        self.question.page_answered(id, now, reply)
    }

    /// The vault's list with the entries `ids`, all of the account the
    /// recorded plan holds.
    fn keys(&mut self, id: u64, ids: &[&str]) -> bool {
        let entries = ids.iter().map(|id| ((*id).to_owned(), ACCOUNT.to_owned()));
        self.question.keys_answered(id, Some(entries.collect()))
    }

    fn save_key(&mut self) {
        let now = self.now();
        self.question.key_saved(ACCOUNT.into(), now);
    }

    fn opens(&mut self) -> Option<String> {
        let now = self.now();
        self.question.opens(now)
    }

    fn press(&mut self, on: bool) -> Operation {
        let operation = self.question.operation(PLAN, on).expect("an answer");
        assert!(self.question.answer(PLAN, on, &operation));
        operation
    }

    /// Presses the answer recorded as `case`, up to the plan's request.
    fn worked_out(&mut self, case: &str, on: bool) -> u64 {
        self.press(on);
        let requests = self.poll();
        let [
            Request::Page {
                id,
                query: PageQuery::Change { .. },
            },
        ] = requests[..]
        else {
            panic!("routing works out the answer: {requests:?}");
        };
        assert!(self.page(id, Ok(page(case))));
        let requests = self.poll();
        let [Request::Plan { id, .. }] = requests[..] else {
            panic!("the edits are planned: {requests:?}");
        };
        id
    }

    /// The same up to the apply's request.
    fn planned(&mut self, case: &str, on: bool) -> u64 {
        let id = self.worked_out(case, on);
        assert!(self.plan(id, plan(case)));
        let requests = self.poll();
        let [Request::Apply { id, ref digest }] = requests[..] else {
            panic!("the plan is applied: {requests:?}");
        };
        assert_eq!(digest, DIGEST);
        id
    }

    fn plan(&mut self, id: u64, plan: PlanView) -> bool {
        let answer = PlanAnswer::Plan(Box::new(plan));
        self.question.planned(id, answer, |_| false)
    }

    fn face(&self) -> Face<'_> {
        self.question.face(PLAN)
    }

    /// Why the last answer wasn't saved, with the buttons in this state.
    fn note(&self, on: bool) -> &Note {
        match self.face() {
            Face::Asks {
                ready,
                note: Some(note),
            } if ready == on => note,
            other => panic!("a note, with the buttons {on}: {other:?}"),
        }
    }
}

#[test]
fn the_question_is_only_ever_what_routing_says() {
    let rig = Rig::on(page("open"));
    assert!(rig.question.open(PLAN));
    assert_eq!(rig.question.about(ACCOUNT).unwrap().id, PLAN);
    assert_eq!(rig.question.about("another"), None);
    assert_eq!(rig.question.refused().unwrap().len(), 1);

    // A second key after a yes for the first: tasks run, and only the new
    // key's plan is undecided.
    let rig = Rig::on(page("second-key-after-a-saved-yes"));
    assert_eq!(rig.question.refused(), None);
    assert_eq!(rig.question.about(ACCOUNT), None);
    assert_eq!(
        rig.question.about("account-example-lab").unwrap().id,
        "example-lab"
    );

    // No member, no question, whatever else the page holds.
    let rig = Rig::on(saved_as("after-no"));
    assert_eq!(rig.question.refused(), None);
    assert_eq!(rig.question.about(ACCOUNT), None);
    assert_eq!(rig.question.operation(PLAN, true), None);
}

#[test]
fn an_entry_is_named_by_its_account_and_else_by_its_id() {
    assert_eq!(account_of(Some("acct"), "apikey:openai"), "acct");
    assert_eq!(account_of(None, "apikey:openai"), "apikey:openai");
}

#[test]
fn the_sentences_name_the_company_that_charges() {
    assert_eq!(
        words::charges("openai-platform"),
        "OpenAI charges for each use."
    );
    assert_eq!(
        words::allowed("openai-platform"),
        "Fonsos may use OpenAI by themselves"
    );
    let entry = |plans: &[&str]| words::entry(plans.iter().copied());
    assert_eq!(
        entry(&["openai-platform"]),
        "Fonsos may not use your OpenAI key by themselves yet."
    );
    assert_eq!(
        entry(&["anthropic-platform", "openai-platform"]),
        "Fonsos may not use your Anthropic and OpenAI keys by themselves yet."
    );
    assert_eq!(
        words::note(&Note::Changed),
        "The settings changed meanwhile. Try again."
    );
}
