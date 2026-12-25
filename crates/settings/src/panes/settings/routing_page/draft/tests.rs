//! The draft played through event by event, with the exact body of every
//! request compared. The pages are the module's draft samples from
//! `fixtures/route-settings-draft-3/`, changed where a test needs another
//! one. No edit is worked out here: a reply names its edits by a letter, so
//! that a request shows which reply it was built on.

use serde_json::{Value, json};

use super::*;
use crate::wire::routing_page::{
    BelowBar, Change, RuleState, Speed, Strategy, Target, TaskChoice, page_reply,
};

mod around;
mod drag;
mod held;
mod order;
mod travel;
mod trouble;

const PAGE: &str = fixture!("route-settings-draft-3/page.reply.json");
const PAGE_CHANGE: &str = fixture!("route-settings-draft-3/page-change.reply.json");
const PAGE_WITHDRAWN: &str = fixture!("route-settings-draft-3/page-withdrawn.reply.json");

const MASON: &str = "prefrontal.mason";
/// The task that follows an order in the samples: an entry without a
/// sign-in, one that can run, and one whose model is retired.
const SUMMARY: &str = "magic-context.summary";
const SOL: &str = "openai/gpt-6.2-sol";
const TERRA: &str = "openai/gpt-6.1-terra";

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn base() -> Value {
    sample(PAGE)["base"].clone()
}

/// Another version of the saved settings.
fn newer_base() -> Value {
    json!({"generation": 18, "digest": "sha256:2222"})
}

/// One settings edit per letter.
fn edits(letters: &str) -> Value {
    let edit = |letter| {
        json!({"module_id": "striatum", "layer": "user",
               "path": format!("/{letter}"), "set": true})
    };
    letters.chars().map(edit).collect()
}

/// The sample page with these edits.
fn page_with(letters: &str) -> Value {
    let mut page = sample(PAGE);
    page["edits"] = edits(letters);
    if !letters.is_empty() {
        page["changes"] = sample(PAGE_CHANGE)["changes"].clone();
    }
    page
}

fn decoded(page: &Value) -> Page {
    page_reply(page.to_string().as_bytes()).unwrap()
}

/// `page` with the member at each pointer set to a value.
fn with(mut page: Value, members: &[(&str, Value)]) -> Value {
    for (pointer, value) in members {
        *page.pointer_mut(pointer).expect(pointer) = value.clone();
    }
    page
}

/// Where the task `id` stands on the sample page.
fn at_task(id: &str, member: &str) -> String {
    let page = sample(PAGE);
    let tasks = page["tasks"].as_array().unwrap();
    let at = tasks.iter().position(|task| task["id"] == id).unwrap();
    format!("/tasks/{at}{member}")
}

/// Where the model `id`'s cell for `task` stands on the sample page.
fn at_cell(id: &str, task: &str, member: &str) -> String {
    let page = sample(PAGE);
    let models = page["models"].as_array().unwrap();
    let at = models.iter().position(|model| model["id"] == id).unwrap();
    format!("/models/{at}/tasks/{task}{member}")
}

fn at_plan(id: &str, member: &str) -> String {
    let page = sample(PAGE);
    let plans = page["plans"].as_array().unwrap();
    let at = plans.iter().position(|plan| plan["id"] == id).unwrap();
    format!("/plans/{at}{member}")
}

fn own(change: Change) -> AskedChange {
    AskedChange::Own(change)
}

fn below_bar() -> AskedChange {
    own(Change::BelowBar {
        task: MASON.into(),
        action: BelowBar::BestEffort,
    })
}

fn speed() -> AskedChange {
    own(Change::Speed {
        task: MASON.into(),
        speed: Speed::Fast,
    })
}

fn rule(model: &str, task: &str, state: RuleState) -> AskedChange {
    own(Change::Rule {
        target: Target::Model(model.into()),
        task: task.into(),
        state,
    })
}

fn never() -> AskedChange {
    rule(TERRA, MASON, RuleState::Never)
}

fn scale(top_score: Option<u32>) -> AskedChange {
    own(Change::QualityScale {
        top_score: top_score.map(Number::from),
    })
}

fn keep_free(plan: &str, percent: u32) -> AskedChange {
    own(Change::KeepFree {
        plan: plan.into(),
        percent: percent.into(),
    })
}

/// The body a change is sent with, on top of the edits of the reply before.
fn change_on(letters: &str, change: &AskedChange) -> Value {
    json!({"base": base(), "edits": edits(letters), "change": change})
}

/// The body that asks for the page as a draft leaves it.
fn draft_of(letters: &str) -> Value {
    json!({"base": base(), "edits": edits(letters)})
}

/// The page as one window shows it, on a connection routing serves it on.
struct Rig {
    draft: PageDraft,
    now: Instant,
}

impl Rig {
    /// The page read for the first time.
    fn new() -> Self {
        Self::on(page_with(""))
    }

    fn on(page: Value) -> Self {
        let mut rig = Self::unread();
        let read = rig.asks(json!({}));
        rig.answers(read, page);
        rig.quiet();
        rig
    }

    fn unread() -> Self {
        let mut draft = PageDraft::default();
        draft.set_eligible(true);
        draft.shown_in(1);
        Self {
            draft,
            now: Instant::now(),
        }
    }

    /// The page with one change already in its draft, as edit `a`.
    fn changed() -> Self {
        let mut rig = Self::new();
        rig.press(&below_bar());
        let sent = rig.asks(change_on("", &below_bar()));
        rig.answers(sent, page_with("a"));
        rig.quiet();
        rig
    }

    fn press(&mut self, change: &AskedChange) {
        assert_eq!(self.draft.press(change, By::Press), Ok(()), "{change:?}");
    }

    fn key(&mut self, change: &AskedChange) {
        assert_eq!(self.draft.press(change, By::Keys), Ok(()), "{change:?}");
    }

    fn sent(&mut self) -> Option<(RequestId, Value)> {
        let request = self.draft.poll(self.now).request?;
        Some((request.id, serde_json::to_value(&request.query).unwrap()))
    }

    /// Exactly this body goes out now, and nothing beside it.
    fn asks(&mut self, body: Value) -> RequestId {
        let (id, sent) = self.sent().expect("a request");
        assert_eq!(sent, body);
        self.quiet();
        id
    }

    /// Nothing goes out now.
    fn quiet(&mut self) {
        assert_eq!(self.sent(), None);
    }

    fn answers(&mut self, id: RequestId, page: Value) {
        assert!(self.draft.answered(id, Ok(decoded(&page))));
    }

    fn fails(&mut self, id: RequestId, failure: Failure) {
        assert!(self.draft.answered(id, Err(failure)));
    }

    fn later(&mut self, seconds: u64) {
        self.now += Duration::from_secs(seconds);
    }

    /// The edits of the page shown.
    fn shown(&self) -> Value {
        serde_json::to_value(&self.draft.page().unwrap().edits).unwrap()
    }

    /// Whether the page takes a press on a control nothing waits for.
    fn live(&self) -> bool {
        self.draft.takes(&keep_free("xai", 15)).is_ok()
    }
}

fn moved() -> Failure {
    Failure::SettingsChanged(None)
}
