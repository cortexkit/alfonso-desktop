//! Saves played through call by call, with every call compared, over the
//! draft samples in `fixtures/route-settings-draft-3/` and settings of the
//! module built to go with them. What a plan or a check read must hold to
//! pass is tested beside that check (`check/tests.rs`); here each answer is
//! one that passes or one that doesn't.

use std::time::Instant;

use serde_json::{Value, json};

use super::*;
use crate::panes::settings::levels::{Half, test_data};
use crate::panes::settings::review::test_plans::{Synthetic, row};
use crate::panes::settings::routing_page::draft::{By, RequestId};
use crate::wire::routing_page::{AskedChange, BelowBar, CAPABILITY, Change, Number, page_reply};
use crate::wire::settings::{
    DraftKey, Level, Refusal, Transition, decode_modules, decode_schema, plan_request,
};

mod answers;
mod around;
mod ends;
mod lost;
mod runs;
mod starts;

const PAGE: &str = fixture!("route-settings-draft-3/page.reply.json");
const PAGE_CHANGE: &str = fixture!("route-settings-draft-3/page-change.reply.json");

/// The two paths the sample's draft writes.
const SCALE: &str = "/quality_at_100";
const TERRA: &str = "/models/openai~1gpt-6.1-terra/not_for";
const STRATEGY: &str = "/accounts/strategy";

/// The sample's base generation.
const GENERATION: u64 = 17;
/// The digest of the plan these tests make.
const DIGEST: &str = "sha256:planned";

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn decoded(page: &Value) -> Page {
    page_reply(page.to_string().as_bytes()).unwrap()
}

/// `reply` with the member at `pointer` set to `value`.
fn with(mut reply: Value, pointer: &str, value: Value) -> Value {
    *reply.pointer_mut(pointer).expect(pointer) = value;
    reply
}

/// The settings a draft starts from, with its edits: the body the sample's
/// draft is asked for with.
fn draft_of(page: &Value) -> Value {
    json!({"base": page["base"], "edits": page["edits"]})
}

fn key() -> DraftKey {
    DraftKey::new("striatum", Level::User)
}

/// This computer's own routing settings before the save.
fn own() -> Value {
    json!({
        "accounts": {"strategy": "hybrid"},
        "models": {"openai/gpt-6.1-terra": {"not_for": ["example.untitled"]}}
    })
}

/// `own` with this many of the sample's two edits.
fn own_after(edits: usize) -> Value {
    let mut own = own();
    if edits > 0 {
        own["quality_at_100"] = json!(2189);
    }
    if edits > 1 {
        own["models"]["openai/gpt-6.1-terra"]["not_for"] = json!(["prefrontal.mason"]);
    }
    own
}

/// `config.show` of the module, with `own` as this computer's document.
fn show_of(own: Value) -> Show {
    serde_json::from_value(json!({
        "module_id": "striatum", "project_id": null, "through": null,
        "base_generation": GENERATION, "effective": {}, "sources": {}, "stamped": true,
        "layers": [{"layer": "user", "document": own}]
    }))
    .unwrap()
}

/// The plan for the sample's draft.
fn plan() -> PlanView {
    let user = |value: Value| (Some(value), "user");
    let rows = [
        row(
            "striatum",
            None,
            SCALE,
            (None, "default"),
            user(json!(2189)),
        ),
        row(
            "striatum",
            None,
            TERRA,
            user(json!(["example.untitled"])),
            user(json!(["prefrontal.mason"])),
        ),
    ];
    Synthetic::for_key(&key()).fields(json!(rows)).plan(DIGEST)
}

fn plan_answer(plan: PlanView) -> PlanAnswer {
    PlanAnswer::Plan(Box::new(plan))
}

fn refusal(code: &str, message: &str) -> Refusal {
    Refusal {
        module_id: "striatum".into(),
        path: SCALE.into(),
        code: code.into(),
        message: message.into(),
    }
}

/// Settings as the app has read them, with routing as the one provider.
struct Computer {
    state: SettingsState,
    reads: Reads,
    review: LevelReview,
    names: ModuleNames,
}

impl Computer {
    /// The schema is here, and the module's settings aren't yet. It is the
    /// one routing serves today, with the scale's setting added.
    fn unread() -> Self {
        let mut served = sample(fixture!("route-settings-schema-v1.2/served.json"));
        served["properties"]["quality_at_100"] =
            json!({"type": "number", "title": "Quality at 100", "x-ck-layers": ["user"]});
        let schema = json!({"module_id": "striatum", "schema_digest": "served", "schema": served});
        let schema = decode_schema(schema.to_string().as_bytes()).unwrap();
        let mut state = SettingsState::default();
        state.schemas.insert("striatum".into(), Ok(schema));
        let mut computer = Self {
            state,
            reads: Reads::default(),
            review: LevelReview::default(),
            names: names(),
        };
        computer.names_pending(None);
        computer
    }

    /// Everything is read, at this generation.
    fn read(generation: u64) -> Self {
        let mut computer = Self::unread();
        let read = computer
            .reads
            .begin(key(), None, &test_data::registry(), 1)
            .unwrap();
        let sources = json!({STRATEGY: "user", TERRA: "user"});
        let mut shown = test_data::show(&read, Half::Shown, generation, own(), sources);
        test_data::layer(&mut shown, "user", None, None, own());
        let above = test_data::show(
            &read,
            Half::Above,
            generation,
            json!({"accounts": {"strategy": "sticky"}, "models": {}}),
            json!({STRATEGY: "default", "/models": "default"}),
        );
        for (half, show) in [(Half::Shown, shown), (Half::Above, above)] {
            assert!(
                computer
                    .reads
                    .receive(&mut computer.state, &read, half, Some(show))
            );
        }
        computer
    }

    /// Settings' list names the plan that waits for approval on its own.
    fn names_pending(&mut self, plan: Option<&str>) {
        let modules = json!({"stamped": true, "modules": [{
            "module_id": "striatum", "gated": true, "status": "adopted",
            "schema_digest": "served", "approved_generation": GENERATION, "pending_plan": plan
        }]});
        self.state.modules = Some(Ok(decode_modules(modules.to_string().as_bytes()).unwrap()));
    }

    fn now(&self) -> Settings<'_> {
        Settings {
            state: &self.state,
            reads: &self.reads,
            review: &self.review,
            names: &self.names,
        }
    }
}

fn names() -> ModuleNames {
    let catalog = json!({"generation": 1, "modules": [{
        "module_id": "striatum", "display_name": "AI Model Routing", "ready": true,
        "roles": [], "control_ops": [], "nonce_verified": true,
        "capabilities": {
            "provides": ["routing/v1", CAPABILITY], "requires": [], "must_never_reach": []
        }
    }]});
    ModuleNames::from_catalog(&serde_json::from_value(catalog).unwrap())
}

/// The change behind the drafts of these tests. What it does to them is in
/// the reply alone.
fn change() -> AskedChange {
    AskedChange::Own(Change::BelowBar {
        task: "prefrontal.mason".into(),
        action: BelowBar::BestEffort,
    })
}

/// Another control's change.
fn another() -> AskedChange {
    AskedChange::Own(Change::KeepFree {
        plan: "xai".into(),
        percent: Number::from(15),
    })
}

/// The page in one window, with the app's part played by [`Rig::turn`].
struct Rig {
    draft: PageDraft,
    save: Save,
    computer: Computer,
    /// Whether this computer's own connection is up.
    here: bool,
    now: Instant,
    /// The last request of the save, and of the draft.
    step: Option<StepId>,
    read: Option<RequestId>,
}

impl Rig {
    /// The page read, without a change.
    fn unchanged() -> Self {
        Self::reading(&sample(PAGE), Computer::read(GENERATION))
    }

    fn reading(page: &Value, computer: Computer) -> Self {
        let mut rig = Self {
            draft: PageDraft::default(),
            save: Save::default(),
            computer,
            here: true,
            now: Instant::now(),
            step: None,
            read: None,
        };
        rig.draft.set_eligible(true);
        rig.draft.shown_in(1);
        rig.sends(&[read()]);
        rig.page(page);
        rig
    }

    /// The page with the sample's draft of two edits.
    fn changed() -> Self {
        Self::unchanged().drafted(&sample(PAGE_CHANGE))
    }

    /// A change answered with `reply`.
    fn drafted(mut self, reply: &Value) -> Self {
        assert_eq!(self.draft.press(&change(), By::Press), Ok(()));
        assert_eq!(self.turn().len(), 1);
        self.page(reply);
        self
    }

    /// The plan asked for.
    fn planning() -> Self {
        let mut rig = Self::changed();
        rig.press();
        rig.sends(&[plan_call()]);
        rig
    }

    /// The plan passed. Its next call hasn't been given out yet.
    fn planned() -> Self {
        Self::planned_as(plan())
    }

    fn planned_as(plan: PlanView) -> Self {
        let mut rig = Self::planning();
        rig.plan(plan_answer(plan));
        rig
    }

    /// The check read asked for.
    fn checking() -> Self {
        Self::planned().goes_on()
    }

    /// The check read passed. The apply hasn't been given out yet.
    fn check_passed() -> Self {
        let mut rig = Self::checking();
        rig.check(Ok(decoded(&sample(PAGE_CHANGE))));
        rig
    }

    /// The apply given out to be sent.
    fn applying() -> Self {
        Self::applying_as(plan())
    }

    fn applying_as(plan: PlanView) -> Self {
        let mut rig = Self::planned_as(plan).goes_on();
        rig.check(Ok(decoded(&sample(PAGE_CHANGE))));
        rig.sends(&[apply_call()]);
        rig
    }

    fn goes_on(mut self) -> Self {
        self.sends(&[check_call()]);
        self
    }

    /// Presses Save changes.
    fn press(&mut self) {
        let operation = self.operation().unwrap();
        assert!(self.tries(&operation));
    }

    fn operation(&self) -> Result<Operation, NotYet> {
        self.save.operation(&self.draft, self.computer.now())
    }

    fn tries(&mut self, operation: &Operation) -> bool {
        self.save
            .press(&mut self.draft, operation, self.computer.now())
    }

    /// The calls the app makes now, the save's before the draft's.
    fn turn(&mut self) -> Vec<Value> {
        let turn = self.save.poll(&mut self.draft, self.here);
        let mut calls = Vec::new();
        for request in turn.requests {
            let (id, call) = match request {
                Request::Plan { id, bases, edits } => (Some(id), plan_request(&edits, bases)),
                Request::Check { id, query } => (Some(id), json!({"check": query})),
                Request::Apply { id, digest } => {
                    (Some(id), json!({"op": "config.apply", "digest": digest}))
                }
                Request::Show { id, module_id } => (Some(id), show_call_of(&module_id)),
                Request::Discard { digest } => {
                    (None, json!({"op": "config.plan_discard", "digest": digest}))
                }
            };
            self.step = id.or(self.step);
            calls.push(call);
        }
        if let Some(request) = self.draft.poll(self.now).request {
            self.read = Some(request.id);
            calls.push(json!({"page": request.query}));
        }
        calls
    }

    /// Exactly these calls go out now, and nothing after them.
    #[track_caller]
    fn sends(&mut self, calls: &[Value]) {
        assert_eq!(self.turn(), calls);
        assert_eq!(self.turn(), [Value::Null; 0], "nothing twice");
    }

    #[track_caller]
    fn plan(&mut self, answer: PlanAnswer) {
        assert!(self.answers_plan(self.step.unwrap(), answer));
    }

    fn answers_plan(&mut self, id: StepId, answer: PlanAnswer) -> bool {
        self.save
            .planned(id, answer, &mut self.draft, self.computer.now())
    }

    #[track_caller]
    fn check(&mut self, answer: Result<Page, Failure>) {
        let id = self.step.unwrap();
        assert!(self.save.checked(id, answer, &mut self.draft));
    }

    #[track_caller]
    fn apply(&mut self, answer: ApplyAnswer) {
        let id = self.step.unwrap();
        assert!(self.save.applied(id, answer, &mut self.draft));
    }

    #[track_caller]
    fn show(&mut self, show: Option<Show>) {
        let id = self.step.unwrap();
        assert!(self.save.shown(id, show.as_ref(), &mut self.draft));
    }

    /// Answers the draft's own request.
    #[track_caller]
    fn page(&mut self, page: &Value) {
        let id = self.read.unwrap();
        assert!(self.draft.answered(id, Ok(decoded(page))));
    }

    /// The connection ends or comes back: `here` for one to this computer
    /// that is up.
    fn link(&mut self, here: bool, eligible: bool) {
        self.draft.link_changed(eligible);
        self.here = here;
    }

    fn says(&self) -> Option<Says> {
        self.save.says(&self.draft).cloned()
    }

    /// The page shown and the draft's edits are still the ones pressed on.
    #[track_caller]
    fn keeps_the_draft(&self) {
        let page = self.draft.page().unwrap();
        assert_eq!(**page, decoded(&sample(PAGE_CHANGE)));
        assert!(self.draft.holds_change());
    }
}

fn plan_call() -> Value {
    json!({
        "op": "config.plan",
        "base_generations": {"striatum": GENERATION},
        "edits": sample(PAGE_CHANGE)["edits"],
    })
}

fn check_call() -> Value {
    json!({"check": draft_of(&sample(PAGE_CHANGE))})
}

fn apply_call() -> Value {
    json!({"op": "config.apply", "digest": DIGEST})
}

fn discard_call() -> Value {
    json!({"op": "config.plan_discard", "digest": DIGEST})
}

fn show_call() -> Value {
    show_call_of("striatum")
}

fn show_call_of(module: &str) -> Value {
    json!({"op": "config.show", "module_id": module})
}

/// The read of the page as saved.
fn read() -> Value {
    json!({"page": {}})
}

/// The draft asked for again.
fn again() -> Value {
    json!({"page": draft_of(&sample(PAGE_CHANGE))})
}
