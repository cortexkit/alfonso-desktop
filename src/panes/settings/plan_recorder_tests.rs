//! Plans reviewed as the Settings page reviews them, from the request to the
//! approval. Review and Approve go through the settings driver's own
//! `review_level` and `approve_level`, and the driver's recorder keeps each
//! request it would send instead of sending it. Each reply is a
//! `config.plan` view from Subconscious's pinned samples
//! (`fixtures/config-settings-v1`), taken as the typed call returns it and
//! read by the same function as a live reply (`plan_answer`). A reply a test
//! calls synthetic keeps a pinned reply's envelope and changes only the
//! members the test names; the pinned files are never changed.
//!
//! Approvals sent (`config.apply`) are counted apart from the operator's
//! prompts. The app never sees those: Subconscious asks the operator only
//! for a plan made with its release stamp that does more than tighten a
//! limit, so one approval sent can mean no prompt at all.

use std::collections::BTreeMap;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::editing::join;
use alfonso_core::panes::settings::file_change::Read as WaitingRead;
use alfonso_core::panes::settings::levels::{Half, Read};
use alfonso_core::panes::settings::review::PlanId;
use alfonso_core::wire::projects::Listing;
use alfonso_core::wire::settings::{EditAction, Show, decode_watch, plan_of};
use serde_json::{Value, json};
use subc_client_rs::{CallError, ConfigPlanView};

use super::edits::{
    SHEET_ADD, enter, sheet_field, sheet_name, sheet_open, sheet_ready, sheet_value, type_over,
    value, wait_for,
};
use super::*;
use crate::shown::Shown;
use crate::source::settings_reads::{
    apply_answer, plan_answer, take_level_apply, take_level_plan, take_registry, take_schema,
    take_shows, take_watch,
};
use crate::source::settings_waiting::{Request as WaitingCall, take_read};

macro_rules! pinned {
    ($name:literal) => {
        serde_json::from_slice::<Value>(include_bytes!(concat!(
            "../../../fixtures/config-settings-v1/",
            $name
        )))
        .unwrap()
    };
}

/// A digest of its own for each synthetic reply, well formed, so the typed
/// reply reads it and the apply call would take it.
fn digest(n: u8) -> String {
    format!("sha256:{}", format!("{n:02x}").repeat(32))
}

/// A `config.plan` reply as Subconscious sends it: `{"op", "view"}`.
#[derive(Clone)]
pub(super) struct Reply(Value);

impl Reply {
    /// The reply of a pinned exchange, exactly as recorded.
    fn pinned(exchange: &Value) -> Self {
        Self(exchange["reply"].clone())
    }

    /// The reply with `value` at `pointer` under its view, replacing what
    /// is there or adding the member.
    fn with(mut self, pointer: &str, value: Value) -> Self {
        let (parent, name) = pointer.rsplit_once('/').unwrap();
        let at = format!("/view{parent}");
        match self.0.pointer_mut(&at) {
            Some(Value::Array(items)) => items[name.parse::<usize>().unwrap()] = value,
            Some(Value::Object(members)) => {
                members.insert(name.to_owned(), value);
            }
            other => panic!("the pinned reply has no object or list at {at}: {other:?}"),
        }
        self
    }

    /// The reply with `value` at `pointer` under its plan's changeset.
    pub(super) fn changeset(self, pointer: &str, value: Value) -> Self {
        self.with(&format!("/plan/changeset{pointer}"), value)
    }

    /// The reply without the member at `pointer` under its plan's
    /// changeset.
    fn without(mut self, pointer: &str) -> Self {
        let (parent, name) = pointer.rsplit_once('/').unwrap();
        self.0
            .pointer_mut(&format!("/view/plan/changeset{parent}"))
            .and_then(Value::as_object_mut)
            .unwrap()
            .shift_remove(name);
        self
    }

    fn fields(self, rows: Value) -> Self {
        self.changeset("/fields", rows)
    }

    /// The reply under the synthetic digest `n`.
    fn digest(self, n: u8) -> Self {
        self.with("/digest", json!(digest(n)))
    }

    fn named(&self) -> String {
        self.0["view"]["digest"].as_str().unwrap().to_owned()
    }

    /// The reply as the typed `config.plan` call returns it: the view, or,
    /// for a view it can't read, the failure the call gives for an unusable
    /// reply.
    fn typed_result(&self) -> Result<ConfigPlanView, CallError> {
        serde_json::from_value(self.0["view"].clone())
            .map_err(|error| CallError::NotSent(Box::new(error)))
    }

    /// The reply as the typed `config.plan` call returns it.
    fn typed(&self) -> ConfigPlanView {
        self.typed_result().expect("a reply the typed call reads")
    }

    /// Whether Subconscious asks the operator before applying the plan:
    /// not for one made without its release stamp, nor for one that only
    /// tightens a limit.
    fn asks_the_operator(&self) -> bool {
        let plan = plan_of(self.typed()).unwrap();
        !plan.unstamped && !plan.tightening_only
    }
}

/// One `fields` row as Subconscious writes it; a null value is an absent
/// side.
pub(super) fn row(
    module: &str,
    project: Option<&str>,
    path: &str,
    old: (Value, &str),
    new: (Value, &str),
) -> Value {
    json!({
        "module_id": module, "project_id": project, "path": path,
        "old": {"kind": "value", "value": old.0}, "old_source": old.1,
        "new": {"kind": "value", "value": new.0}, "new_source": new.1,
        "apply": "live", "reasons": []
    })
}

/// The schema `module` declared, as the pinned plan `exchange` recorded it.
fn declared(exchange: &Value, module: &str) -> Value {
    let previous = &exchange["reply"]["view"]["plan"]["changeset"]["apply_plan"]["previous"];
    previous[format!("{{\"Declaration\":\"{module}\"}}")]["value"]["value"]["value"]["schema"]
        .clone()
}

/// A settings watch resync listing `module`'s own row at `generation`.
pub(super) fn module_watch(module: &str, generation: u64, stamped: bool) -> Value {
    json!({"op": "config.watch", "event": "resync", "stamped": stamped, "modules": [{
        "module_id": module, "status": "adopted", "gated": true,
        "approved_generation": generation, "active_generation": generation
    }]})
}

/// The pinned resync of module `a` with projects A and B in workspace W,
/// made over to `generation` and the release stamp `stamped`.
fn project_watch(generation: u64, stamped: bool) -> Value {
    let mut watch = pinned!("project-watch.resync.json");
    watch["stamped"] = json!(stamped);
    for row in watch["modules"].as_array_mut().unwrap() {
        row["approved_generation"] = json!(generation);
        row["active_generation"] = json!(generation);
    }
    watch
}

/// The project registry: A and B in workspace W, Elsewhere in X.
fn registry() -> Listing {
    serde_json::from_value(json!({"projects": [
        {"projectId": "A", "workspaceId": "W", "name": "First"},
        {"projectId": "B", "workspaceId": "W", "name": "Second"},
        {"projectId": "Elsewhere", "workspaceId": "X", "name": "Third"}
    ]}))
    .unwrap()
}

/// What a bench reviews: the draft's level, its module's schema, the
/// settings watch, and the two reads the draft is measured against at
/// `generation`, each as `(effective, sources)`.
pub(super) struct Setup {
    pub(super) key: DraftKey,
    pub(super) schema: Value,
    pub(super) watch: Value,
    pub(super) generation: u64,
    pub(super) shown: (Value, Value),
    pub(super) above: (Value, Value),
}

/// What Review asked for: the request's identity, its base generations and
/// its edits as the typed call encodes them.
pub(super) struct Planned {
    id: PlanId,
    bases: BTreeMap<String, u64>,
    pub(super) edits: Value,
}

/// A linked window on one module's Settings page at one level, its gate
/// settled, with the settings driver's requests recorded, not sent.
pub(super) struct Bench {
    // A recorder test can keep several independent windows alive. Keep
    // their app states off the test thread's stack.
    pub(super) rt: Box<Runtime<App>>,
    pub(super) key: DraftKey,
    /// The read the level answers with, again whenever it is read again:
    /// its generation and its two halves.
    settings: (u64, (Value, Value), (Value, Value)),
    /// Requests recorded before the bench was ready, which no count here
    /// includes.
    start: usize,
    /// Requests already looked through for the level's reads.
    pub(super) seen: usize,
    /// The waiting plan the level's read names, if any.
    pending: Option<String>,
}

impl Bench {
    pub(super) fn new(setup: Setup) -> Self {
        let Setup {
            key,
            schema,
            watch,
            generation,
            shown,
            above,
        } = setup;
        let schema = decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": key.module_id, "schema_digest": "recorded", "schema": schema
            }))
            .unwrap(),
        )
        .unwrap();
        let watch = decode_watch(&serde_json::to_vec(&watch).unwrap())
            .unwrap()
            .unwrap();
        let mut rt = Box::new(window());
        let page = key.clone();
        rt.update(move |s, _| {
            s.settings_waiting.calls = Some(Vec::new());
            linked(s);
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            take_watch(&mut s.data, watch);
            take_registry(&mut s.data, Some(registry()));
            take_schema(&mut s.data, page.module_id.clone(), Ok(schema));
            s.show_view_keyed(crate::views::SETTINGS_PLACE);
            s.windows.first_mut().panes.settings.page = Page::Module(page.module_id.clone());
            s.windows.first_mut().panes.settings.level = page.level.clone();
        });
        let mut bench = Self {
            rt,
            key,
            settings: (generation, shown, above),
            start: 0,
            seen: 0,
            pending: None,
        };
        bench.reread();
        // Answer the registry read a workspace page asks for with the same
        // listing.
        if calls(&bench.rt).contains(&Request::Registry) {
            bench
                .rt
                .update(|s, _| take_registry(&mut s.data, Some(registry())));
        }
        settle(&mut bench.rt, 3);
        bench.start = calls(&bench.rt).len();
        bench.seen = bench.start;
        crate::gate::take_authorized();
        crate::gate::take_attempted();
        bench
    }

    /// Answer the driver's next read of the level as the bench was set up.
    fn reread(&mut self) {
        let (generation, shown, above) = self.settings.clone();
        self.read(generation, shown, above);
    }

    /// Leave the page for another and come back, as a person does: the
    /// review closes, and the level is read again on return.
    fn leave_and_return(&mut self) {
        self.rt
            .update(|s, _| s.windows.first_mut().panes.settings.page = Page::Appearance);
        settle(&mut self.rt, 3);
        let module = self.key.module_id.clone();
        self.rt
            .update(move |s, _| s.windows.first_mut().panes.settings.page = Page::Module(module));
        settle(&mut self.rt, 3);
        self.reread();
    }

    /// The settings watch resyncs with `event`.
    pub(super) fn resync(&mut self, event: Value) {
        let event = decode_watch(&serde_json::to_vec(&event).unwrap())
            .unwrap()
            .unwrap();
        self.rt.update(move |s, _| take_watch(&mut s.data, event));
        settle(&mut self.rt, 3);
    }

    /// Answer the driver's next read of the level at `generation`.
    pub(super) fn read(&mut self, generation: u64, shown: (Value, Value), above: (Value, Value)) {
        let key = self.key.clone();
        let seen = self.seen;
        let find = |rt: &Runtime<App>| {
            calls(rt)
                .iter()
                .enumerate()
                .skip(seen)
                .find_map(|(at, call)| match call {
                    Request::Shows(read) if *read.key() == key => Some((at, read.clone())),
                    _ => None,
                })
        };
        wait_for(&mut self.rt, |rt| find(rt).is_some());
        let (at, read) = find(&self.rt).unwrap();
        self.seen = at + 1;
        let shown = show(&read, Half::Shown, generation, &shown, &self.pending);
        let above = show(&read, Half::Above, generation, &above, &self.pending);
        self.rt
            .update(move |s, _| take_shows(&mut s.data, &read, Some(shown), Some(above)));
        settle(&mut self.rt, 3);
    }

    fn stage(&mut self, path: &str, action: EditAction) {
        let key = self.key.clone();
        let path = path.to_owned();
        self.rt.update(move |s, _| {
            assert!(
                s.data
                    .settings
                    .draft_forms(&key)
                    .unwrap()
                    .stage(&path, action),
                "the draft takes the edit"
            );
        });
        settle(&mut self.rt, 3);
    }

    pub(super) fn held(&self) -> Vec<alfonso_core::wire::settings::Edit> {
        self.rt.state.data.settings.drafts[&self.key]
            .held()
            .to_vec()
    }

    /// Press Review through the driver, then open its dialog as the foot's
    /// Review… does: exactly one `config.plan` request for this draft goes
    /// out, and nothing else.
    pub(super) fn review(&mut self) -> Planned {
        let before = calls(&self.rt).len();
        let key = self.key.clone();
        self.rt.update(move |s, tx| {
            Driver::review_level(s, tx.window_key(), &key);
            let pane = pane_id(s);
            crate::dialog::settings_review::open(s, tx.window_key(), pane, &key);
        });
        let sent = &calls(&self.rt)[before..];
        let [Request::LevelPlan { id, bases, edits }] = sent else {
            panic!("Review sends one plan request and nothing else, not {sent:?}");
        };
        assert_eq!(id.key, self.key);
        let planned = Planned {
            id: id.clone(),
            bases: bases.clone(),
            edits: serde_json::to_value(edits).unwrap(),
        };
        settle(&mut self.rt, 3);
        planned
    }

    /// Deliver `reply` to the request `id` as the typed call returns it.
    fn answer(&mut self, id: &PlanId, reply: &Reply) {
        let answer = plan_answer(reply.typed_result());
        let id = id.clone();
        self.rt
            .update(move |s, _| take_level_plan(&mut s.data, &id, answer));
        settle(&mut self.rt, 3);
    }

    /// The Approve the card offers now: the review it is for and what a
    /// press of it authorizes.
    fn approval(&self) -> Option<(PlanId, Operation)> {
        let data = &self.rt.state.data;
        let owner = Driver::owner(&self.rt.state, crate::state::FIRST);
        let approve = Driver::level_review(data)
            .card(&data.settings, Driver::level_reads(data), &self.key, owner)?
            .approve?;
        Some((approve.plan, approve.operation))
    }

    /// Press the drawn Approve button, by keyboard.
    fn press_approve(&mut self) {
        enter(&mut self.rt, crate::dialog::settings_review::APPLY);
        settle(&mut self.rt, 2);
    }

    /// A press that reaches Approve through a button drawn earlier, for the
    /// review and operation it was drawn with.
    fn press_cached(&mut self, (plan, operation): &(PlanId, Operation)) {
        let (plan, operation) = (plan.clone(), operation.clone());
        self.rt.update(move |s, tx| {
            Driver::approve_level(
                s,
                &plan,
                crate::dialog::settings_review::APPLY,
                operation,
                tx,
            );
        });
        settle(&mut self.rt, 2);
    }

    /// Deliver the answer to the approval sent last.
    fn applied(&mut self, answer: Result<(), CallError>) {
        let id = calls(&self.rt)
            .iter()
            .rev()
            .find_map(|call| match call {
                Request::LevelApply { id, .. } => Some(id.clone()),
                _ => None,
            })
            .expect("an approval was sent");
        let answer = apply_answer(answer);
        self.rt
            .update(move |s, _| take_level_apply(&mut s.data, &id, answer));
        settle(&mut self.rt, 3);
    }

    pub(super) fn sent(&self) -> &[Request] {
        &calls(&self.rt)[self.start..]
    }

    /// The digest of each approval sent (`config.apply`), in order.
    pub(super) fn applies(&self) -> Vec<String> {
        self.sent()
            .iter()
            .filter_map(|call| match call {
                Request::LevelApply { operation, .. } => Some(operation.target.clone()),
                _ => None,
            })
            .collect()
    }

    /// The digest of each plan given back (`config.plan_discard`), in order.
    pub(super) fn discards(&self) -> Vec<String> {
        self.sent()
            .iter()
            .filter_map(|call| match call {
                Request::Discard(digest) => Some(digest.clone()),
                _ => None,
            })
            .collect()
    }

    fn set_aside(&self) -> Option<&'static str> {
        Driver::level_review(&self.rt.state.data).set_aside(&self.key)
    }

    /// Whether the page shows `words`.
    pub(super) fn shows(&self, words: &str) -> bool {
        self.rt
            .elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(words)))
    }

    /// Answer `planned` with `reply` and press the Approve its card
    /// offers: one approval of exactly that reply's digest goes out,
    /// authorized once at the gate, and the draft goes once it is applied.
    pub(super) fn approve(&mut self, planned: &Planned, reply: &Reply) {
        self.answer(&planned.id, reply);
        self.approve_open(planned, reply);
    }

    /// Press the Approve of the card `reply` opened for `planned`.
    fn approve_open(&mut self, planned: &Planned, reply: &Reply) {
        let (plan, operation) = self.approval().expect("the plan is approvable");
        assert_eq!(plan, planned.id);
        assert_eq!(operation.target, reply.named());
        let before = self.applies().len();
        let discarded = self.discards().len();
        self.press_approve();
        assert_eq!(self.applies()[before..], [reply.named()]);
        assert_eq!(crate::gate::take_authorized(), [operation]);
        self.applied(Ok(()));
        assert!(!self.rt.state.data.settings.drafts.contains_key(&self.key));
        self.press_cached(&(plan, operation_of(reply)));
        assert_eq!(self.applies().len(), before + 1, "no second approval");
        assert_eq!(
            self.discards().len(),
            discarded,
            "the approved plan isn't given back"
        );
    }

    /// Answer `planned` with `reply` and check nothing approves it: no
    /// Approve, no approval sent even for a press made on an earlier
    /// button, and no plan given back but this reply's own, at most once.
    fn never_approved(&mut self, planned: &Planned, reply: &Reply) {
        self.answer(&planned.id, reply);
        assert!(self.approval().is_none(), "the card offers no Approve");
        self.press_cached(&(planned.id.clone(), operation_of(reply)));
        assert!(self.applies().is_empty());
        assert!(
            crate::gate::take_attempted().is_empty(),
            "the press reached no gate"
        );
        assert!(
            self.discards()
                .iter()
                .all(|discarded| *discarded == reply.named()),
            "only the reply's own plan may go back: {:?}",
            self.discards()
        );
        assert!(self.discards().len() <= 1);
    }

    /// Press Cancel for the review the window shows, as its card's button
    /// does: the press names that review.
    pub(super) fn cancel(&mut self) {
        let plan = Driver::level_review(&self.rt.state.data)
            .unsent()
            .cloned()
            .expect("a review to cancel");
        self.rt
            .update(move |s, tx| Driver::cancel_level(s, &plan, tx));
        settle(&mut self.rt, 3);
    }

    /// The review of a change made in the settings files finds `view`, a
    /// plan Subconscious filed for it, through that review's own reader.
    fn files_change(&mut self, view: &Value) {
        let plan = plan_of(serde_json::from_value(view.clone()).unwrap()).unwrap();
        self.rt.update(move |s, _| {
            let mut started = None;
            Shown::apply(&mut s.data.settings_waiting, |inbox| {
                inbox.waiting.recheck();
                started = inbox.waiting.begin_read();
                false
            });
            let serial = started.unwrap_or_else(|| {
                s.settings_waiting
                    .calls
                    .as_deref()
                    .unwrap()
                    .iter()
                    .rev()
                    .find_map(|call| match call {
                        WaitingCall::Status { serial, .. } => Some(*serial),
                        _ => None,
                    })
                    .expect("the reader asked")
            });
            take_read(&mut s.data, serial, WaitingRead::Plan(Box::new(plan)));
        });
        settle(&mut self.rt, 3);
    }
}

/// What a press of Approve on `reply`'s card authorizes.
fn operation_of(reply: &Reply) -> Operation {
    Operation {
        kind: "config.apply",
        target: reply.named(),
        choice: "Approve".into(),
    }
}

/// One half of `read`'s answer at `generation`, as `config.show` gives it,
/// naming `pending` as the waiting plan. The shown half carries the level's
/// own file: each value whose source is the level.
fn show(
    read: &Read,
    half: Half,
    generation: u64,
    (effective, sources): &(Value, Value),
    pending: &Option<String>,
) -> Show {
    let target = read.target(half);
    let level = &read.key().level;
    let mut layers = Vec::new();
    if half == Half::Shown {
        let mut document = json!({});
        for (path, source) in sources.as_object().unwrap() {
            if source.as_str() == Some(level.layer())
                && let Some(value) = effective.pointer(path)
            {
                put(&mut document, path, value.clone());
            }
        }
        let mut layer = json!({"layer": level.layer(), "document": document});
        match level {
            Level::Workspace(id) => layer["workspace_id"] = json!(id),
            Level::Project(id) => layer["project_id"] = json!(id),
            Level::User => {}
        }
        layers.push(layer);
    }
    serde_json::from_value(json!({
        "module_id": read.key().module_id, "project_id": target.project_id,
        "through": target.through, "base_generation": generation,
        "effective": effective, "sources": sources, "layers": layers, "stamped": false,
        "pending_plan": pending
    }))
    .unwrap()
}

/// Put `value` into `document` at the JSON pointer `path`, making the
/// objects on the way.
fn put(document: &mut Value, path: &str, value: Value) {
    let mut at = document;
    let names: Vec<String> = path
        .split('/')
        .skip(1)
        .map(|name| name.replace("~1", "/").replace("~0", "~"))
        .collect();
    let (last, ancestors) = names.split_last().unwrap();
    for name in ancestors {
        at = at
            .as_object_mut()
            .unwrap()
            .entry(name.clone())
            .or_insert_with(|| json!({}));
    }
    at.as_object_mut().unwrap().insert(last.clone(), value);
}

/// Everywhere's draft of `demo` as `plan-edit.json` recorded it: the
/// person's own file sets `/limit` to 1, on an install without the release
/// stamp, at generation 0.
fn demo_everywhere() -> (Bench, Value) {
    let exchange = pinned!("plan-edit.json");
    let bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: declared(&exchange, "demo"),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (json!({"limit": 1}), json!({"/limit": "user"})),
        above: (json!({"limit": 1}), json!({"/limit": "default"})),
    });
    (bench, exchange)
}

/// Workspace W's draft of `a` as `project-plan-edit.json` recorded it: W's
/// file sets `/limit` to 4, read through project A, at generation 0, with
/// projects A and B in W.
fn workspace_w() -> (Bench, Value) {
    let exchange = pinned!("project-plan-edit.json");
    let bench = Bench::new(Setup {
        key: DraftKey::new("a", Level::Workspace("W".into())),
        schema: declared(&exchange, "a"),
        watch: project_watch(0, false),
        generation: 0,
        shown: (json!({"limit": 4}), json!({"/limit": "workspace"})),
        above: (json!({"limit": 1}), json!({"/limit": "default"})),
    });
    (bench, exchange)
}

/// A project has moved since the directory was listed. Even after the one
/// automatic refresh also names the old workspace, Read again must be able
/// to ask for a new list before reading through another project.
#[test]
fn recorder_read_again_after_two_workspace_mismatches_asks_for_a_new_listing() {
    use alfonso_core::panes::settings::review::{CompareState, PlanAnswer};

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let draft = bench.held();
    let planned = bench.review();
    bench
        .rt
        .update(|s, _| take_level_plan(&mut s.data, &planned.id, PlanAnswer::BaseChanged));
    let listings = |bench: &Bench| {
        bench
            .sent()
            .iter()
            .filter(|r| matches!(r, Request::Registry))
            .count()
    };
    let reads = |bench: &Bench| {
        bench
            .sent()
            .iter()
            .filter_map(|r| match r {
                Request::Shows(read) if read.key() == &bench.key => Some(read.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    for pass in 1..=2 {
        settle(&mut bench.rt, 3);
        let asked = reads(&bench);
        assert_eq!(asked.len(), pass);
        let read = asked.last().unwrap();
        assert_eq!(read.target(Half::Shown).project_id.as_deref(), Some("A"));
        let mut wrong = show(read, Half::Shown, 1, &bench.settings.1, &None);
        wrong.layers[0].workspace_id = Some("X".into());
        let above = show(read, Half::Above, 1, &bench.settings.2, &None);
        bench
            .rt
            .update(|s, _| take_shows(&mut s.data, read, Some(wrong), Some(above)));
        settle(&mut bench.rt, 3);
        assert_eq!(listings(&bench), 1, "only one automatic retry");
        if pass == 1 {
            bench
                .rt
                .update(|s, _| take_registry(&mut s.data, Some(registry())));
        }
    }
    let data = &bench.rt.state.data;
    let owner = Driver::owner(&bench.rt.state, crate::state::FIRST);
    let compared = Driver::level_review(data)
        .comparison(&data.settings, Driver::level_reads(data), &bench.key, owner)
        .unwrap();
    assert_eq!(compared.state, CompareState::Failed);
    bench
        .rt
        .update(|s, tx| Driver::close_comparison(s, tx.window_key(), &compared.id));
    let retry = format!("settings-foot-read-again-{}", pane_id(&bench.rt.state));
    enter(&mut bench.rt, &retry);
    settle(&mut bench.rt, 3);
    assert_eq!(
        listings(&bench),
        2,
        "Read again must request a fresh project list"
    );
    assert_eq!(
        reads(&bench).len(),
        2,
        "no read through the rejected project"
    );
    let listed = serde_json::from_value(json!({"projects": [
        {"projectId": "A", "workspaceId": "X", "name": "First"},
        {"projectId": "B", "workspaceId": "W", "name": "Second"}
    ]}))
    .unwrap();
    bench
        .rt
        .update(|s, _| take_registry(&mut s.data, Some(listed)));
    settle(&mut bench.rt, 3);
    let asked = reads(&bench);
    assert_eq!(asked.len(), 3);
    let read = &asked[2];
    assert_eq!(read.target(Half::Shown).project_id.as_deref(), Some("B"));
    let shown = show(read, Half::Shown, 1, &bench.settings.1, &None);
    let above = show(read, Half::Above, 1, &bench.settings.2, &None);
    bench
        .rt
        .update(|s, _| take_shows(&mut s.data, read, Some(shown), Some(above)));
    wait_for(&mut bench.rt, |rt| has(rt, words::SAVED_CHANGED_COMPARE));
    assert_eq!(bench.held(), draft);
    assert_eq!(
        bench
            .sent()
            .iter()
            .filter(|r| matches!(r, Request::LevelPlan { .. }))
            .count(),
        1
    );
    assert!(bench.applies().is_empty() && bench.discards().is_empty());
}

/// A map of entries that each hold one list, as Subconscious's worked
/// examples for `config.plan` declare it (`patternProperties`).
fn rules() -> Value {
    json!({"type": "object", "properties": {"rules": {
        "type": "object",
        "patternProperties": {"^.+$": {
            "type": "object",
            "properties": {"hosts": {"type": "array", "items": {"type": "string"}}}
        }}
    }}})
}

/// Everywhere's draft of `demo` over the rules `shown` holds.
fn demo_rules(shown: (Value, Value)) -> Bench {
    Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: rules(),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown,
        above: (json!({}), json!({})),
    })
}

/// The pinned Everywhere plan's envelope, under the synthetic digest `n`,
/// with `rows` for its fields.
pub(super) fn everywhere_reply(n: u8, rows: Value) -> Reply {
    Reply::pinned(&pinned!("plan-edit.json"))
        .digest(n)
        .fields(rows)
}

/// The recorded Everywhere edit: Review asks for exactly the recorded
/// request, and the recorded reply is approved once. Subconscious, without
/// its release stamp, asks the operator nothing, yet one approval goes out.
#[test]
fn recorder_everywhere_edit_sends_the_recorded_request_and_one_approval() {
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let planned = bench.review();
    assert_eq!(planned.edits, exchange["request"]["edits"]);
    assert_eq!(
        json!(planned.bases),
        exchange["request"]["base_generations"]
    );
    let reply = Reply::pinned(&exchange);
    assert!(!reply.asks_the_operator());
    bench.approve(&planned, &reply);
    assert_eq!(bench.applies().len(), 1);
}

/// Example 1 of the published examples: a list under the map key `a/b~c`
/// is one escaped segment, `a~1b~0c`, in the request and in the decoded
/// effect, and the reordered list is approved.
#[test]
fn recorder_a_slash_and_tilde_key_stays_one_escaped_segment() {
    let mut bench = demo_rules((
        json!({"rules": {"a/b~c": {"hosts": ["x", "y"]}}}),
        json!({"/rules/a~1b~0c/hosts": "user"}),
    ));
    let path = join(&join("/rules", "a/b~c"), "hosts");
    bench.stage(&path, EditAction::Set(json!(["y", "x"])));
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": "demo", "layer": "user", "path": "/rules/a~1b~0c/hosts", "set": ["y", "x"]}])
    );
    assert_eq!(planned.bases, BTreeMap::from([("demo".into(), 0)]));
    let reply = everywhere_reply(
        1,
        json!([row(
            "demo",
            None,
            "/rules/a~1b~0c/hosts",
            (json!(["x", "y"]), "user"),
            (json!(["y", "x"]), "user")
        )]),
    );
    assert_eq!(
        plan_of(reply.typed()).unwrap().fields[0].path,
        "/rules/a~1b~0c/hosts"
    );
    bench.approve(&planned, &reply);
}

/// Example 2: the first child of an empty object gives two rows, the
/// object's own (`{}` becoming the filled object) and the child's from
/// absent, and both approve. An object row that also brings a sibling the
/// edit never made is a mismatch: nothing is approved, only that plan goes
/// back, once, and the draft stays.
#[test]
fn recorder_an_empty_object_s_first_child_needs_both_rows_and_no_stray_sibling() {
    let shown = (json!({"rules": {"k": {}}}), json!({"/rules/k": "user"}));
    let reply = |n: u8, object: Value| {
        everywhere_reply(
            n,
            json!([
                row(
                    "demo",
                    None,
                    "/rules/k",
                    (json!({}), "default"),
                    (object, "user")
                ),
                row(
                    "demo",
                    None,
                    "/rules/k/hosts",
                    (Value::Null, "default"),
                    (json!(["x"]), "user")
                )
            ]),
        )
    };
    let mut bench = demo_rules(shown.clone());
    bench.stage("/rules/k/hosts", EditAction::Set(json!(["x"])));
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": "demo", "layer": "user", "path": "/rules/k/hosts", "set": ["x"]}])
    );
    bench.approve(&planned, &reply(2, json!({"hosts": ["x"]})));

    let mut bench = demo_rules(shown);
    bench.stage("/rules/k/hosts", EditAction::Set(json!(["x"])));
    let held = bench.held();
    let sibling = reply(3, json!({"hosts": ["x"], "other": 1}));
    let planned = bench.review();
    bench.never_approved(&planned, &sibling);
    assert_eq!(bench.set_aside(), Some(words::PLAN_MISMATCH));
    assert!(bench.shows(words::PLAN_MISMATCH));
    assert_eq!(bench.discards(), [sibling.named()]);
    assert_eq!(bench.held(), held);
}

/// The same value from another source is a change. The editor holds no
/// edit that sets the value a setting already shows, so the same-value
/// change it makes is this one: removing the person's own value where it
/// equals the default underneath. The row keeps the value and changes its
/// source, and approves.
#[test]
fn recorder_the_same_value_from_another_source_is_a_change() {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: json!({"type": "object", "properties": {"min_chars": {"type": "integer", "default": 250}}}),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (json!({"min_chars": 250}), json!({"/min_chars": "user"})),
        above: (json!({"min_chars": 250}), json!({"/min_chars": "default"})),
    });
    bench.stage("/min_chars", EditAction::Remove);
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": "demo", "layer": "user", "path": "/min_chars", "remove": true}])
    );
    let reply = everywhere_reply(
        4,
        json!([row(
            "demo",
            None,
            "/min_chars",
            (json!(250), "user"),
            (json!(250), "default")
        )]),
    );
    bench.approve(&planned, &reply);
}

/// Example 4: an Everywhere edit of `a` changes the global view; project
/// A, which sets its own value, has no row, and none is missing.
#[test]
fn recorder_a_global_row_stands_without_a_row_for_the_project_that_shadows_it() {
    let exchange = pinned!("project-plan-edit.json");
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("a", Level::User),
        schema: declared(&exchange, "a"),
        watch: project_watch(0, false),
        generation: 0,
        shown: (json!({"limit": 2}), json!({"/limit": "user"})),
        above: (json!({"limit": 1}), json!({"/limit": "default"})),
    });
    bench.stage("/limit", EditAction::Set(json!(8)));
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": "a", "layer": "user", "path": "/limit", "set": 8}])
    );
    let reply = everywhere_reply(
        5,
        json!([row(
            "a",
            None,
            "/limit",
            (json!(2), "user"),
            (json!(8), "user")
        )]),
    )
    .changeset("/apply_plan/edit_plan/write_back/0/module_id", json!("a"));
    bench.approve(&planned, &reply);
}

/// The recorded add of a new map entry that only tightens a limit, on an
/// install with the release stamp: its old side is a null value from the
/// default, the way Subconscious records an absent side. It is approved
/// once, and Subconscious asks the operator nothing for it.
#[test]
fn recorder_the_pinned_tightening_map_entry_add_is_approved_without_an_operator_prompt() {
    let exchange = pinned!("plan-edit-tightening-map-entry.json");
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: declared(&exchange, "demo"),
        watch: module_watch("demo", 1, true),
        generation: 1,
        shown: (
            json!({"limits": {"team": 20}}),
            json!({"/limits/team": "user"}),
        ),
        above: (json!({}), json!({})),
    });
    bench.stage("/limits/tools", EditAction::Set(json!(8)));
    let planned = bench.review();
    assert_eq!(planned.edits, exchange["request"]["edits"]);
    assert_eq!(
        json!(planned.bases),
        exchange["request"]["base_generations"]
    );
    let reply = Reply::pinned(&exchange);
    assert!(!reply.asks_the_operator());
    bench.approve(&planned, &reply);
    assert_eq!(bench.applies().len(), 1);
}

/// Removing the person's own value puts back the inherited default: the
/// row goes from their value to the default's, from its source.
#[test]
fn recorder_a_proved_reset_to_the_inherited_value_is_approved() {
    let exchange = pinned!("plan-edit.json");
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: declared(&exchange, "demo"),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown: (json!({"limit": 4}), json!({"/limit": "user"})),
        above: (json!({"limit": 1}), json!({"/limit": "default"})),
    });
    bench.stage("/limit", EditAction::Remove);
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": "demo", "layer": "user", "path": "/limit", "remove": true}])
    );
    let reply = everywhere_reply(
        6,
        json!([row(
            "demo",
            None,
            "/limit",
            (json!(4), "user"),
            (json!(1), "default")
        )]),
    );
    bench.approve(&planned, &reply);
}

/// A map entry the edit creates brings exactly its schema's defaults:
/// with them the plan approves; without one, or with a default the schema
/// doesn't declare, nothing is approved and the draft stays.
#[test]
fn recorder_a_created_map_entry_brings_exactly_its_schema_defaults() {
    let bench = || {
        let mut bench = Bench::new(Setup {
            key: DraftKey::new("demo", Level::User),
            schema: json!({"type": "object", "properties": {"models": {
                "type": "object",
                "additionalProperties": {"type": "object", "properties": {
                    "x": {"type": "integer"}, "y": {"type": "integer", "default": 3}
                }}
            }}}),
            watch: module_watch("demo", 0, false),
            generation: 0,
            shown: (
                json!({"models": {"bar": {"x": 1, "y": 3}}}),
                json!({"/models/bar/x": "user", "/models/bar/y": "default"}),
            ),
            above: (json!({}), json!({})),
        });
        bench.stage("/models/foo", EditAction::Set(json!({"x": 2})));
        bench
    };
    let member = |path: &str, new: Value, source: &str| {
        row("demo", None, path, (Value::Null, "default"), (new, source))
    };
    let x = member("/models/foo/x", json!(2), "user");
    let y = member("/models/foo/y", json!(3), "default");
    let mut exact = bench();
    let planned = exact.review();
    exact.approve(&planned, &everywhere_reply(7, json!([x, y])));

    for (n, rows, why) in [
        (8, json!([x]), words::PLAN_UNVERIFIED),
        (
            9,
            json!([x, y, member("/models/foo/z", json!(1), "default")]),
            words::PLAN_MISMATCH,
        ),
    ] {
        let mut other = bench();
        let held = other.held();
        let reply = everywhere_reply(n, rows);
        let planned = other.review();
        other.never_approved(&planned, &reply);
        assert_eq!(other.set_aside(), Some(why));
        assert_eq!(other.discards(), [reply.named()]);
        assert_eq!(other.held(), held);
    }
}

/// The recorded workspace edit: Review asks for exactly the recorded
/// request, which names workspace W and no project, and the recorded reply,
/// whose one row is project A reading W's file, is approved once. The same
/// plan under a base revision other than the module's generation is
/// approved too: they are different counters.
#[test]
fn recorder_workspace_edit_sends_the_recorded_request_and_one_approval() {
    let (mut bench, exchange) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let planned = bench.review();
    assert_eq!(planned.edits, exchange["request"]["edits"]);
    assert_eq!(
        json!(planned.bases),
        exchange["request"]["base_generations"]
    );
    let reply = Reply::pinned(&exchange);
    assert!(!reply.asks_the_operator());
    bench.approve(&planned, &reply);

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let planned = bench.review();
    let revised = Reply::pinned(&exchange)
        .digest(10)
        .with("/base_revision", json!(7))
        .with("/plan/base_revision", json!(7));
    assert_eq!(plan_of(revised.typed()).unwrap().base_revision, 7);
    bench.approve(&planned, &revised);
}

/// Published example 5: on an install with the release stamp, projects A
/// and B both read workspace W's file and both override `/limit`, so the
/// plan for W's edit has no rows at all, though it writes W's file and
/// names both readers. That is not a change of nothing: nothing shows the
/// new value, so the draft stays, the page says the plan couldn't be
/// checked, and no approval goes out.
#[test]
fn recorder_a_fully_masked_workspace_write_keeps_the_draft_and_sends_no_approval() {
    let exchange = pinned!("project-plan-edit.json");
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("a", Level::Workspace("W".into())),
        schema: declared(&exchange, "a"),
        watch: project_watch(2, true),
        generation: 2,
        shown: (json!({"limit": 4}), json!({"/limit": "workspace"})),
        above: (json!({"limit": 1}), json!({"/limit": "default"})),
    });
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let masked = Reply::pinned(&exchange)
        .digest(20)
        .with("/unstamped", json!(false))
        .changeset("/apply_plan/edit_plan/unstamped", json!(false))
        .fields(json!([]))
        .changeset("/affected_projects", json!(["A", "B"]))
        .changeset(
            "/apply_plan/tuple_targets",
            json!([{"module": "a", "project": "A"}, {"module": "a", "project": "B"}]),
        );
    let planned = bench.review();
    bench.never_approved(&planned, &masked);
    assert_eq!(bench.set_aside(), Some(words::PLAN_UNVERIFIED));
    assert!(bench.shows(words::PLAN_UNVERIFIED));
    assert!(!bench.shows(words::NOTHING_WOULD_CHANGE));
    assert_eq!(bench.held(), held);
    assert_eq!(bench.discards(), [masked.named()]);
}

/// Plans whose rows look right but whose write is not the draft's: another
/// workspace's file, project A's own file, a second file, or the person's
/// own file as well. Each is set aside unapproved; only its own plan goes
/// back, once, and the draft stays.
#[test]
fn recorder_a_plan_writing_another_file_sends_no_approval() {
    let exchange = pinned!("project-plan-edit.json");
    let pinned = Reply::pinned(&exchange);
    let files = "/apply_plan/project_file_approvals";
    let file =
        exchange["reply"]["view"]["plan"]["changeset"]["apply_plan"]["project_file_approvals"][0]
            .clone();
    let mut project_file = file.clone();
    project_file["target"]["layer"] = json!("project");
    project_file["target"]["project_id"] = json!("A");
    project_file["target"]
        .as_object_mut()
        .unwrap()
        .shift_remove("workspace_id");
    let mut user_file =
        pinned!("plan-edit.json")["reply"]["view"]["plan"]["changeset"]["apply_plan"]["edit_plan"]
            ["write_back"][0]
            .clone();
    user_file["module_id"] = json!("a");
    for (name, reply) in [
        (
            "another workspace",
            pinned
                .clone()
                .digest(11)
                .changeset(&format!("{files}/0/target/workspace_id"), json!("X")),
        ),
        (
            "project A's own file",
            pinned
                .clone()
                .digest(12)
                .changeset(files, json!([project_file.clone()])),
        ),
        (
            "a second file",
            pinned
                .clone()
                .digest(13)
                .changeset(files, json!([file.clone(), project_file.clone()])),
        ),
        (
            "the person's own file as well",
            pinned.clone().digest(14).changeset(
                "/apply_plan/edit_plan/write_back",
                json!([user_file.clone()]),
            ),
        ),
    ] {
        let (mut bench, _) = workspace_w();
        bench.stage("/limit", EditAction::Set(json!(8)));
        let held = bench.held();
        let planned = bench.review();
        bench.never_approved(&planned, &reply);
        assert_eq!(bench.set_aside(), Some(words::PLAN_MISMATCH), "{name}");
        assert_eq!(bench.discards(), [reply.named()], "{name}");
        assert_eq!(bench.held(), held, "{name}");
    }

    // Everywhere's plan that writes another module's own file.
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let other = Reply::pinned(&exchange).digest(15).changeset(
        "/apply_plan/edit_plan/write_back/0/module_id",
        json!("other"),
    );
    let planned = bench.review();
    bench.never_approved(&planned, &other);
    assert_eq!(bench.set_aside(), Some(words::PLAN_MISMATCH));
    assert_eq!(bench.discards(), [other.named()]);
}

/// Every plan Subconscious makes for an edit carries an edit plan; a
/// capture of the files as they stand never does. W's plan without one,
/// though it writes W's file and its row is the edit, is not this edit's:
/// it isn't approved, and, being another review's, isn't given back.
#[test]
fn recorder_a_plan_without_an_edit_plan_is_never_this_edit_s() {
    let (mut bench, exchange) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let capture = Reply::pinned(&exchange)
        .digest(35)
        .without("/apply_plan/edit_plan");
    let planned = bench.review();
    bench.never_approved(&planned, &capture);
    assert_eq!(bench.set_aside(), Some(words::PLAN_MISMATCH));
    settle(&mut bench.rt, 3);
    assert!(bench.discards().is_empty());
    assert_eq!(bench.held(), held);
}

/// A workspace plan with a row for a project of another workspace can't be
/// checked; a reply giving a timing the typed call doesn't know is
/// unusable, its digest never read; a refused plan shows its refusal and no
/// Approve; and a refused plan whose rows aren't the edit is a mismatch,
/// its rows never drawn. None sends an approval, and none gives back any
/// plan but its own, once.
#[test]
fn recorder_unverified_untold_refused_and_mismatched_plans_send_no_approval() {
    let exchange = pinned!("project-plan-edit.json");
    let a_row = |apply: &str| {
        let mut row = row(
            "a",
            Some("A"),
            "/limit",
            (json!(4), "workspace"),
            (json!(8), "workspace"),
        );
        row["apply"] = json!(apply);
        row
    };
    let refusal = json!([{
        "module_id": "a", "path": "/limit", "code": "value_invalid",
        "message": "must be a whole number"
    }]);
    let elsewhere = row(
        "a",
        Some("Elsewhere"),
        "/limit",
        (json!(4), "workspace"),
        (json!(8), "workspace"),
    );
    let stray = row(
        "a",
        None,
        "/other",
        (json!(1), "default"),
        (json!(2), "workspace"),
    );
    let reply = |n: u8, rows: Value| Reply::pinned(&exchange).digest(n).fields(rows);

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let unverified = reply(16, json!([a_row("live"), elsewhere]));
    let planned = bench.review();
    bench.never_approved(&planned, &unverified);
    assert_eq!(bench.set_aside(), Some(words::PLAN_UNVERIFIED));
    assert_eq!(bench.discards(), [unverified.named()]);

    // The typed call reads no timing it doesn't know: the reply is unusable,
    // its digest unread, and nothing is approved or given back.
    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let untold = reply(17, json!([a_row("after_the_moon_sets")]));
    assert!(untold.typed_result().is_err());
    let planned = bench.review();
    bench.never_approved(&planned, &untold);
    // Nothing was decoded, so the slot is already free. Even a queued
    // Cancel for that request cannot give back a digest we never read.
    assert!(
        Driver::level_review(&bench.rt.state.data)
            .unsent()
            .is_none()
    );
    bench
        .rt
        .update(move |s, tx| Driver::cancel_level(s, &planned.id, tx));
    settle(&mut bench.rt, 3);
    assert!(bench.discards().is_empty());

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let refused = reply(18, json!([])).with("/refusals", refusal.clone());
    let planned = bench.review();
    bench.never_approved(&planned, &refused);
    assert!(bench.shows("must be a whole number"), "the refusal shows");
    assert!(bench.discards().is_empty());
    bench.cancel();
    assert_eq!(bench.discards(), [refused.named()]);

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let mismatched = reply(19, json!([stray])).with("/refusals", refusal);
    let planned = bench.review();
    bench.never_approved(&planned, &mismatched);
    assert_eq!(bench.set_aside(), Some(words::PLAN_MISMATCH));
    assert!(bench.shows(words::PLAN_MISMATCH));
    assert!(!bench.shows("/other") && !bench.shows("must be a whole number"));
    assert_eq!(bench.discards(), [mismatched.named()]);
}

/// A plan that adopts project A's and workspace W's files as they stand,
/// waiting as a change made in the files, comes back for project A's edit
/// with rows that look like the edit. It is never this editor's: it isn't
/// approved and isn't given back, whether or not the module rows name it.
#[test]
fn recorder_a_pending_file_adoption_plan_is_neither_approved_nor_given_back() {
    let exchange = pinned!("project-plan-edit.json");
    let capture = Reply::pinned(&pinned!("project-plan-capture.json"));
    for named in [true, false] {
        let mut watch = project_watch(2, true);
        if named {
            watch["modules"][0]["pending_plan"] = json!(capture.named());
        }
        let mut bench = Bench::new(Setup {
            key: DraftKey::new("a", Level::Project("A".into())),
            schema: declared(&exchange, "a"),
            watch,
            generation: 2,
            shown: (json!({"limit": 1}), json!({"/limit": "default"})),
            above: (json!({"limit": 1}), json!({"/limit": "default"})),
        });
        bench.stage("/limit", EditAction::Set(json!(9)));
        let held = bench.held();
        let planned = bench.review();
        assert_eq!(
            planned.edits,
            json!([{"module_id": "a", "layer": "project", "project_id": "A", "path": "/limit", "set": 9}])
        );
        bench.never_approved(&planned, &capture);
        // Named as waiting, it is set aside before its write is looked at.
        let why = if named {
            words::PLAN_UNVERIFIED
        } else {
            words::PLAN_MISMATCH
        };
        assert_eq!(bench.set_aside(), Some(why));
        settle(&mut bench.rt, 3);
        assert!(bench.discards().is_empty(), "the adoption stays waiting");
        assert_eq!(bench.held(), held);
    }
}

/// While the review of a change made in the person's settings file shows
/// that change, an answer to this editor's request under the same digest is
/// that review's plan, even with matching rows: it is neither approved nor
/// given back from here. A plan of this editor's own beside it still
/// approves.
#[test]
fn recorder_the_waiting_file_change_s_plan_is_never_approved_or_given_back_here() {
    let card = pinned!("settings-card-open.json");
    let (mut bench, exchange) = demo_everywhere();
    bench.files_change(&card["plan_get_view"]);
    let filed = card["plan_get_view"]["digest"].as_str().unwrap().to_owned();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let held = bench.held();
    let same = Reply::pinned(&exchange).with("/digest", json!(filed));
    let planned = bench.review();
    bench.never_approved(&planned, &same);
    assert_eq!(bench.set_aside(), Some(words::PLAN_UNVERIFIED));
    settle(&mut bench.rt, 3);
    assert!(
        bench.discards().is_empty(),
        "the change in the file stays waiting"
    );
    assert_eq!(bench.held(), held);

    let planned = bench.review();
    bench.approve(&planned, &Reply::pinned(&exchange));
}

/// The real watch and both pending plans for one user file. Returning the
/// capture to the editor must neither approve it nor take it away from the
/// file review. The requested edit can still be approved on its own.
#[test]
fn recorder_only_applies_the_edit_when_a_file_capture_is_pending_too() {
    let edit = pinned!("pending-edit-plan.json");
    let capture = Reply::pinned(&pinned!("pending-capture-plan.json"));
    let shown = pinned!("pending-both-show.reply.json");
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("sample-reader", Level::User),
        schema: declared(&edit, "sample-reader"),
        watch: pinned!("pending-capture-watch.resync.json"),
        generation: shown["base_generation"].as_u64().unwrap(),
        shown: (shown["effective"].clone(), shown["sources"].clone()),
        above: (
            shown["layers"][0]["document"].clone(),
            json!({"/limit": "default", "/group/enabled":"default"}),
        ),
    });
    bench.pending = Some(shown["pending_plan"].as_str().unwrap().to_owned());
    assert_eq!(bench.pending, Some(capture.named()));
    bench.leave_and_return();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let planned = bench.review();
    assert_eq!(planned.edits, edit["request"]["edits"]);
    assert_eq!(json!(planned.bases), edit["request"]["base_generations"]);
    bench.never_approved(&planned, &capture);
    assert!(bench.discards().is_empty());
    assert_eq!(bench.held(), held);
    let planned = bench.review();
    let own = Reply::pinned(&edit);
    bench.approve(&planned, &own);
    assert_eq!(bench.applies(), [own.named()]);
    assert!(bench.discards().is_empty());
}

/// A capture of the person's settings file waits, and a module's row or a
/// level's read names its digest before any plan of it is read. An answer
/// to this editor's request under that digest, its rows matching the edit,
/// is never approved, and no answer under it is given back, late or not.
/// The edit's own plan, under another digest, still approves beside it.
#[test]
fn recorder_a_capture_a_row_or_a_read_names_is_never_approved_or_given_back() {
    let exchange = pinned!("plan-edit.json");
    let capture = Reply::pinned(&exchange).digest(40);
    for named_by in ["a module's row", "a level's read"] {
        let mut watch = module_watch("demo", 0, false);
        if named_by == "a module's row" {
            watch["modules"][0]["pending_plan"] = json!(capture.named());
        }
        let mut bench = Bench::new(Setup {
            key: DraftKey::new("demo", Level::User),
            schema: declared(&exchange, "demo"),
            watch,
            generation: 0,
            shown: (json!({"limit": 1}), json!({"/limit": "user"})),
            above: (json!({"limit": 1}), json!({"/limit": "default"})),
        });
        if named_by == "a level's read" {
            bench.pending = Some(capture.named());
            bench.leave_and_return();
        }
        bench.stage("/limit", EditAction::Set(json!(4)));
        let held = bench.held();
        let late = bench.review();
        bench.leave_and_return();
        let planned = bench.review();
        bench.answer(&late.id, &capture);
        bench.never_approved(&planned, &capture);
        assert_eq!(
            bench.set_aside(),
            Some(words::PLAN_UNVERIFIED),
            "{named_by}"
        );
        settle(&mut bench.rt, 3);
        assert!(bench.discards().is_empty(), "{named_by}");
        assert_eq!(bench.held(), held, "{named_by}");

        let planned = bench.review();
        bench.approve(&planned, &Reply::pinned(&exchange));
    }
}

/// Review is pressed, left while its plan is being made, and pressed again
/// for the very same request. The first request's plan comes late under
/// digest D, and the page polls before the second answer: D isn't given
/// back, because Subconscious names identical plans alike and the second
/// answer is D too. That answer approves exactly once.
#[test]
fn recorder_a_late_identical_plan_is_not_given_back_from_under_the_next_review() {
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let first = bench.review();
    bench.leave_and_return();
    assert!(
        !Driver::level_review(&bench.rt.state.data).planning(&bench.key),
        "leaving cancelled the plan being made"
    );
    let second = bench.review();
    assert_ne!(first.id, second.id);
    assert_eq!(
        (&first.edits, &first.bases),
        (&second.edits, &second.bases),
        "the same request again"
    );
    let reply = Reply::pinned(&exchange);
    bench.answer(&first.id, &reply);
    settle(&mut bench.rt, 3);
    assert!(bench.discards().is_empty(), "the next answer may be D");
    bench.answer(&second.id, &reply);
    settle(&mut bench.rt, 3);
    assert!(bench.discards().is_empty(), "D is the open plan");
    bench.approve_open(&second, &reply);
    assert_eq!(bench.applies(), [reply.named()]);
    assert!(bench.discards().is_empty());
}

/// As above, with the first request's late plan under another digest: it is
/// given back once the second answer is in, exactly once, and the second
/// plan approves once.
#[test]
fn recorder_a_late_different_plan_is_given_back_once_after_the_next_answer() {
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let first = bench.review();
    bench.leave_and_return();
    let second = bench.review();
    let late = Reply::pinned(&exchange).digest(41);
    bench.answer(&first.id, &late);
    settle(&mut bench.rt, 3);
    assert!(bench.discards().is_empty());
    let reply = Reply::pinned(&exchange);
    bench.answer(&second.id, &reply);
    settle(&mut bench.rt, 6);
    assert_eq!(bench.discards(), [late.named()]);
    bench.approve_open(&second, &reply);
    assert_eq!(bench.discards(), [late.named()]);
}

/// A first review opens plan D and is cancelled; a second, for the same
/// draft, gets D again. A press carried over from the first review's
/// button holds exactly the operation the second card offers, yet it
/// approves nothing and never reaches the gate. The second card's own
/// Approve then sends exactly one approval.
#[test]
fn recorder_a_press_from_an_earlier_review_never_approves_a_later_one_with_the_same_digest() {
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let reply = Reply::pinned(&exchange);
    let first = bench.review();
    bench.answer(&first.id, &reply);
    let earlier = bench.approval().expect("the first card offers Approve");
    enter(&mut bench.rt, crate::dialog::settings_review::BACK);
    settle(&mut bench.rt, 3);
    assert_eq!(bench.discards(), [reply.named()], "cancelled, D goes back");
    let second = bench.review();
    assert_eq!(second.edits, first.edits);
    bench.answer(&second.id, &reply);
    let now = bench.approval().expect("the second card offers Approve");
    assert_eq!(now.1, earlier.1, "the same operation");
    assert_ne!(now.0, earlier.0, "for another review");
    bench.press_cached(&earlier);
    assert!(bench.applies().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    bench.approve_open(&second, &reply);
    assert_eq!(bench.applies(), [reply.named()]);
}

/// A shared value can change without an edit to the local file. The daemon
/// then refuses the old plan and the same approval cannot be tried again.
#[test]
fn recorder_a_stale_shared_setting_requires_a_new_review_without_erasing_the_draft() {
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let draft = bench.held();
    let reply = Reply::pinned(&exchange);
    let planned = bench.review();
    bench.answer(&planned.id, &reply);
    let pressed = bench.approval().unwrap();
    bench.press_approve();
    assert_eq!(bench.applies(), [reply.named()]);
    bench.applied(Err(CallError::Module(subc_protocol::ErrorBody::new(
        "plan_stale",
        "a fleet setting the plan edits changed; plan again",
    ))));
    assert_eq!(bench.held(), draft);
    assert_eq!(bench.discards(), [reply.named()]);
    assert!(bench.approval().is_none());
    bench.press_cached(&pressed);
    assert_eq!(bench.applies(), [reply.named()]);
    assert!(
        bench
            .sent()
            .iter()
            .any(|request| { matches!(request, Request::Shows(read) if read.key() == &bench.key) })
    );
}

/// The approval goes out and its answer is lost. The draft stays locked,
/// the level is read again, no press sends anything more, and once the
/// fresh read is in the page says the answer was lost; nothing is ever
/// sent again on its own.
#[test]
fn recorder_a_lost_approval_answer_is_read_again_and_never_sent_twice() {
    let (mut bench, exchange) = demo_everywhere();
    bench.stage("/limit", EditAction::Set(json!(4)));
    let reply = Reply::pinned(&exchange);
    let planned = bench.review();
    bench.answer(&planned.id, &reply);
    let pressed = bench.approval().unwrap();
    bench.press_approve();
    assert_eq!(bench.applies(), [reply.named()]);
    assert_eq!(
        crate::gate::take_authorized(),
        std::slice::from_ref(&pressed.1)
    );
    bench.applied(Err(CallError::OutcomeUnknown("the answer was lost".into())));
    let locked = |bench: &Bench| Driver::level_review(&bench.rt.state.data).locked(&bench.key);
    assert!(locked(&bench));
    bench.press_cached(&pressed);
    bench.read(
        0,
        (json!({"limit": 4}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    assert!(!locked(&bench));
    assert_eq!(
        Driver::level_review(&bench.rt.state.data).notice(&bench.key),
        Some(words::APPLY_NO_REPLY)
    );
    bench.press_cached(&pressed);
    settle(&mut bench.rt, 6);
    assert_eq!(bench.applies(), [reply.named()], "never sent again");
    assert!(crate::gate::take_authorized().is_empty());
}

/// The B row a workspace W plan carries besides A's when B reads W's file
/// unmasked too.
fn b_row() -> Value {
    row(
        "a",
        Some("B"),
        "/limit",
        (json!(4), "workspace"),
        (json!(8), "workspace"),
    )
}

/// While W's plan is being made the settings watch resyncs at generation 0
/// with the draft unchanged, and the level, read again, holds another value
/// for the edited setting. When the plan comes it is set aside, never
/// approved; only it goes back, once, and the draft stays.
#[test]
fn recorder_a_resync_bringing_another_value_while_the_plan_is_made_revokes_it() {
    let (mut bench, exchange) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let planned = bench.review();
    bench.resync(project_watch(0, false));
    bench.read(
        0,
        (json!({"limit": 5}), json!({"/limit": "workspace"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    let reply = Reply::pinned(&exchange);
    bench.never_approved(&planned, &reply);
    assert_eq!(bench.set_aside(), Some(words::PLAN_BASE_CHANGED));
    assert_eq!(bench.discards(), [reply.named()]);
    assert_eq!(bench.held(), held);
}

/// W's card is open when the watch resyncs at generation 0 and the level,
/// read again, gives the edited setting another source. The card goes, a
/// press made on its button sends nothing and reaches no gate, its plan
/// goes back once, and the draft stays.
#[test]
fn recorder_a_resync_bringing_another_source_after_the_card_opens_revokes_it() {
    let (mut bench, exchange) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let reply = Reply::pinned(&exchange);
    let planned = bench.review();
    bench.answer(&planned.id, &reply);
    let pressed = bench.approval().expect("the card offers Approve");
    bench.resync(project_watch(0, false));
    assert!(
        bench.approval().is_none(),
        "nothing approves while it is read"
    );
    bench.read(
        0,
        (json!({"limit": 4}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    assert!(bench.approval().is_none());
    assert_eq!(bench.set_aside(), Some(words::PLAN_BASE_CHANGED));
    bench.press_cached(&pressed);
    assert!(bench.applies().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(bench.discards(), [reply.named()]);
    assert_eq!(bench.held(), held);
}

/// W's plan is being made when the level, read again after a resync at
/// generation 0, holds another value, and then, read again once more,
/// the value it held before. The check the plan was asked under is void
/// for good: when the plan comes it is set aside, never approved.
#[test]
fn recorder_a_value_that_changes_and_changes_back_never_revives_the_plan() {
    let (mut bench, exchange) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let planned = bench.review();
    bench.resync(project_watch(0, false));
    bench.read(
        0,
        (json!({"limit": 5}), json!({"/limit": "workspace"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    bench.resync(project_watch(0, false));
    bench.reread();
    let reply = Reply::pinned(&exchange);
    bench.never_approved(&planned, &reply);
    assert_eq!(bench.set_aside(), Some(words::PLAN_BASE_CHANGED));
    assert_eq!(bench.discards(), [reply.named()]);
    assert_eq!(bench.held(), held);
}

/// W's card is open when the settings watch announces a new generation of
/// the module. Before the level can be read again, the card is gone and a
/// press made on its button sends nothing.
#[test]
fn recorder_a_watch_announcing_a_new_generation_voids_the_open_review_at_once() {
    let (mut bench, exchange) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let reply = Reply::pinned(&exchange);
    let planned = bench.review();
    bench.answer(&planned.id, &reply);
    let pressed = bench.approval().expect("the card offers Approve");
    let event = decode_watch(&serde_json::to_vec(&project_watch(1, false)).unwrap())
        .unwrap()
        .unwrap();
    bench.rt.update(move |s, _| take_watch(&mut s.data, event));
    assert!(bench.approval().is_none(), "gone before any read");
    assert_eq!(bench.set_aside(), Some(words::PLAN_BASE_CHANGED));
    bench.press_cached(&pressed);
    assert!(bench.applies().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
}

/// W's plan names project B, and the watch resyncs at generation 0 without
/// B, as when B leaves the registry: the plan's check no longer stands,
/// whether the plan is still being made or its card is open. Nothing is
/// approved, a press made on the card's button sends nothing, and the
/// draft stays, even once the level reads as before.
#[test]
fn recorder_a_resync_dropping_a_project_the_plan_names_revokes_it() {
    let exchange = pinned!("project-plan-edit.json");
    let reply = Reply::pinned(&exchange).digest(30).fields(json!([
        row(
            "a",
            Some("A"),
            "/limit",
            (json!(4), "workspace"),
            (json!(8), "workspace")
        ),
        b_row()
    ]));
    let dropped = pinned!("project-watch.drop.resync.json");

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let held = bench.held();
    let planned = bench.review();
    bench.resync(dropped.clone());
    bench.reread();
    bench.never_approved(&planned, &reply);
    assert_eq!(bench.set_aside(), Some(words::PLAN_BASE_CHANGED));
    assert_eq!(bench.discards(), [reply.named()]);
    assert_eq!(bench.held(), held);

    let (mut bench, _) = workspace_w();
    bench.stage("/limit", EditAction::Set(json!(8)));
    let planned = bench.review();
    bench.answer(&planned.id, &reply);
    let pressed = bench.approval().expect("A and B both read W's file");
    bench.resync(dropped);
    assert!(bench.approval().is_none());
    bench.press_cached(&pressed);
    bench.reread();
    assert!(
        bench.approval().is_none(),
        "the same read again brings nothing back"
    );
    bench.press_cached(&pressed);
    assert!(bench.applies().is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    assert_eq!(bench.discards(), [reply.named()]);
    assert_eq!(bench.held(), held);
}

/// Project A's draft of `a` as Subconscious's recorded project edits
/// (`project-plan-edit-project*.json`) begin: A's own file sets `/limit`
/// to 4 over the default of 1, at generation 2, on an install with the
/// release stamp.
fn project_a(exchange: &Value) -> Bench {
    Bench::new(Setup {
        key: DraftKey::new("a", Level::Project("A".into())),
        schema: declared(exchange, "a"),
        watch: project_watch(2, true),
        generation: 2,
        shown: (json!({"limit": 4}), json!({"/limit": "project"})),
        above: (json!({"limit": 1}), json!({"/limit": "default"})),
    })
}

/// The recorded project Set: Review asks for exactly the recorded request,
/// and the recorded reply, one row for project A and one write of A's own
/// file, is approved once. Its base revision (5) is not the module's
/// generation (2), which doesn't matter. It only raises a limit that may
/// only rise, so Subconscious asks the operator nothing.
#[test]
fn recorder_project_set_sends_the_recorded_request_and_one_approval() {
    let exchange = pinned!("project-plan-edit-project.json");
    let mut bench = project_a(&exchange);
    bench.stage("/limit", EditAction::Set(json!(8)));
    let planned = bench.review();
    assert_eq!(planned.edits, exchange["request"]["edits"]);
    assert_eq!(
        json!(planned.bases),
        exchange["request"]["base_generations"]
    );
    let reply = Reply::pinned(&exchange);
    assert_ne!(plan_of(reply.typed()).unwrap().base_revision, 2);
    assert!(!reply.asks_the_operator());
    bench.approve(&planned, &reply);
    assert_eq!(bench.applies().len(), 1);
}

/// The project file alone is not enough. Unless the edit also tells us
/// which user files it would write, the review can't rule out a second
/// write outside the project. Don't approve or discard an unknown plan.
#[test]
fn recorder_an_unreadable_edit_plan_is_not_proof_of_a_project_only_write() {
    let exchange = pinned!("project-plan-edit-project.json");
    for bad in [
        json!(false),
        json!([]),
        json!({}),
        json!({"write_back": null}),
        json!({"write_back": {}}),
    ] {
        let mut bench = project_a(&exchange);
        bench.stage("/limit", EditAction::Set(json!(8)));
        let planned = bench.review();
        let held = bench.held();
        let reply = Reply::pinned(&exchange).changeset("/apply_plan/edit_plan", bad);
        bench.never_approved(&planned, &reply);
        assert!(bench.discards().is_empty());
        assert_eq!(bench.held(), held);
    }
}

/// The recorded project Remove: A's override goes and the setting returns
/// to its default, still one write of A's own file, approved once. It
/// lowers the limit, so Subconscious asks the operator; one approval goes
/// out all the same.
#[test]
fn recorder_project_remove_sends_the_recorded_request_and_one_approval() {
    let exchange = pinned!("project-plan-edit-project-remove.json");
    let mut bench = project_a(&exchange);
    bench.stage("/limit", EditAction::Remove);
    let planned = bench.review();
    assert_eq!(planned.edits, exchange["request"]["edits"]);
    assert_eq!(
        json!(planned.bases),
        exchange["request"]["base_generations"]
    );
    let reply = Reply::pinned(&exchange);
    assert_ne!(plan_of(reply.typed()).unwrap().base_revision, 2);
    assert!(reply.asks_the_operator());
    bench.approve(&planned, &reply);
    assert_eq!(bench.applies().len(), 1);
}

// The Add sheet, reached as a person reaches it: the setting's own page,
// its Add, the sheet's fields and the sheet's Add. Each test reads the
// draft itself, then what Review asks for; nothing is ever approved.

/// Everywhere's draft of `demo` with `properties` for its schema, its
/// settings `shown` as `(effective, sources)` and the level above as
/// `above`, at generation 0.
fn sheet_bench_over(properties: Value, shown: (Value, Value), above: (Value, Value)) -> Bench {
    Bench::new(Setup {
        key: DraftKey::new("demo", Level::User),
        schema: json!({"type": "object", "properties": properties}),
        watch: module_watch("demo", 0, false),
        generation: 0,
        shown,
        above,
    })
}

/// [`sheet_bench_over`] with nothing set above.
fn sheet_bench(properties: Value, shown: (Value, Value)) -> Bench {
    sheet_bench_over(properties, shown, (json!({}), json!({})))
}

/// One Everywhere edit of `demo`, as the plan request writes it.
fn set_at(path: &str, value: Value) -> Value {
    json!({"module_id": "demo", "layer": "user", "path": path, "set": value})
}

/// A plan request's edits in the order of their paths.
fn by_path(edits: &Value) -> Vec<Value> {
    let mut edits = edits.as_array().expect("a list of edits").clone();
    edits.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    edits
}

impl Bench {
    /// Opens the own page of the setting at `path`, as its row's link does,
    /// and answers the level's read again if the page asks for it.
    fn values_page(&mut self, path: &str) {
        let page = Page::Values(self.key.module_id.clone(), path.to_owned());
        self.rt.update(move |s, tx| go(s, pane_id(s), page, tx));
        settle(&mut self.rt, 3);
        self.answer_reads();
    }

    /// Answers, as the bench was set up, a read of the level asked for
    /// since the last one answered.
    fn answer_reads(&mut self) {
        let key = self.key.clone();
        let asked = calls(&self.rt)
            .iter()
            .skip(self.seen)
            .any(|call| matches!(call, Request::Shows(read) if *read.key() == key));
        if asked {
            self.reread();
        }
    }

    fn draft(&self) -> Option<alfonso_core::panes::settings::editing::Draft> {
        self.rt.state.data.settings.drafts.get(&self.key).cloned()
    }

    fn change_at(&self, path: &str) -> Option<EditAction> {
        self.draft()?.change_at(path).cloned()
    }

    /// Presses the Add under the setting at `path` by keyboard. The sheet
    /// opens and the draft is exactly as it was.
    #[track_caller]
    fn open_sheet(&mut self, path: &str) {
        let before = self.draft();
        let add = value(&self.rt, path);
        enter(&mut self.rt, &add);
        wait_for(&mut self.rt, sheet_open);
        assert_eq!(self.draft(), before, "opening the sheet is no edit");
    }

    /// Types `text` over the sheet's name box, which changes no draft.
    #[track_caller]
    fn name(&mut self, text: &str) {
        let before = self.draft();
        let name = sheet_name(&mut self.rt);
        type_over(&mut self.rt, &name, text);
        assert_eq!(self.draft(), before, "typing is no edit");
    }

    /// Types `text` over the sheet's value box `at`, which changes no
    /// draft.
    #[track_caller]
    fn fill(&mut self, at: usize, text: &str) {
        let field = sheet_value(&mut self.rt, at);
        self.type_into(&field, text);
    }

    /// Types `text` over the sheet's value box labelled `label`.
    #[track_caller]
    fn fill_labelled(&mut self, label: &str, text: &str) {
        let field = sheet_field(&mut self.rt, label);
        self.type_into(&field, text);
    }

    #[track_caller]
    fn type_into(&mut self, field: &str, text: &str) {
        let before = self.draft();
        type_over(&mut self.rt, field, text);
        assert_eq!(self.draft(), before, "typing is no edit");
    }

    /// Picks, from the menu of the sheet's value `at`, the choice `down`
    /// places below the first, which changes no draft.
    #[track_caller]
    fn pick(&mut self, at: usize, down: usize) {
        let before = self.draft();
        let menu = sheet_value(&mut self.rt, at);
        enter(&mut self.rt, &menu);
        for _ in 0..down {
            push(&mut self.rt, Key::Down);
        }
        push(&mut self.rt, Key::Enter);
        settle(&mut self.rt, 2);
        assert_eq!(self.draft(), before, "picking is no edit");
    }

    /// Presses the sheet's Add by keyboard: it acts, and the sheet closes.
    #[track_caller]
    fn add(&mut self) {
        assert!(sheet_ready(&self.rt), "Add can be pressed");
        enter(&mut self.rt, SHEET_ADD);
        assert!(!sheet_open(&self.rt), "Add closes the sheet");
    }

    /// The sheet's Add can't be pressed, and the sheet shows `words`.
    #[track_caller]
    fn refused(&self, words: &str) {
        assert!(!sheet_ready(&self.rt), "Add waits");
        assert!(self.shows(words), "the sheet says {words:?}");
    }

    /// The requests that ask for a plan, approve one or give one back.
    fn writes(&self) -> Vec<&Request> {
        self.sent()
            .iter()
            .filter(|call| {
                matches!(
                    call,
                    Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
                )
            })
            .collect()
    }

    /// Closes the sheet with Escape, adding nothing.
    fn escape(&mut self) {
        let before = self.draft();
        push(&mut self.rt, Key::Escape);
        crate::dialog::discard::let_go_if_asked(&mut self.rt);
        assert!(!sheet_open(&self.rt), "Escape closes the sheet");
        assert_eq!(self.draft(), before, "Escape adds nothing");
    }
}

/// A free-text list's Add: nothing reaches the draft until Add, which
/// holds the whole list, the saved items as they were and the new one at
/// its end. Review asks for exactly that list, and nothing is applied
/// before it is approved.
#[test]
fn recorder_sheet_free_text_item_is_the_whole_list_in_one_set() {
    let mut bench = sheet_bench(
        json!({"tags": {"type": "array", "title": "Tags", "items": {"type": "string"}}}),
        (json!({"tags": ["a b", "c"]}), json!({"/tags": "user"})),
    );
    bench.values_page("/tags");
    bench.open_sheet("/tags");
    assert!(!sheet_ready(&bench.rt), "an empty box is no item");
    bench.fill(0, "d e");
    bench.add();
    let whole = json!(["a b", "c", "d e"]);
    assert_eq!(
        bench.change_at("/tags"),
        Some(EditAction::Set(whole.clone()))
    );
    assert_eq!(bench.held().len(), 1);
    let planned = bench.review();
    assert_eq!(planned.edits, json!([set_at("/tags", whole)]));
    assert!(bench.applies().is_empty());
}

/// Maps of numbers, choices and switches. A default the sheet shows is
/// the person's once they press Add. A choice, and a switch with no
/// default, start at Choose… and Add waits until one is picked. Each Add
/// is one Set at its own key; Review asks for exactly those three.
#[test]
fn recorder_sheet_number_choice_and_switch_maps_stage_what_the_sheet_shows() {
    let mut bench = sheet_bench(
        json!({
            "limits": {"type": "object", "title": "Limits",
                "additionalProperties": {"type": "integer", "title": "Limit", "default": 5}},
            "modes": {"type": "object", "title": "Modes",
                "additionalProperties": {"type": "string", "enum": ["fast", "careful"]}},
            "flags": {"type": "object", "title": "Flags",
                "additionalProperties": {"type": "boolean"}}
        }),
        (json!({"limits": {"a": 1}}), json!({"/limits/a": "user"})),
    );
    bench.values_page("/limits");
    bench.open_sheet("/limits");
    bench.name("b");
    let limit = sheet_value(&mut bench.rt, 0);
    assert!(
        bench
            .rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&limit) && e.text.as_deref() == Some("5")),
        "the default is shown in the box"
    );
    bench.add();
    assert_eq!(
        bench.change_at("/limits/b"),
        Some(EditAction::Set(json!(5)))
    );

    for (map, name) in [("/modes", "m"), ("/flags", "f")] {
        bench.values_page(map);
        bench.open_sheet(map);
        bench.name(name);
        bench.refused(words::CHOOSE);
        // The first choice of each: fast, and On.
        bench.pick(0, 0);
        bench.add();
    }
    assert_eq!(
        bench.change_at("/modes/m"),
        Some(EditAction::Set(json!("fast")))
    );
    assert_eq!(
        bench.change_at("/flags/f"),
        Some(EditAction::Set(json!(true)))
    );
    assert_eq!(bench.held().len(), 3);
    let planned = bench.review();
    assert_eq!(
        by_path(&planned.edits),
        [
            set_at("/flags/f", json!(true)),
            set_at("/limits/b", json!(5)),
            set_at("/modes/m", json!("fast"))
        ]
    );
    assert!(bench.applies().is_empty());
}

/// Zero and an explicit Off are values like any other: each is staged as
/// picked or typed, never dropped as if nothing were given.
#[test]
fn recorder_sheet_zero_and_off_are_kept() {
    let mut bench = sheet_bench(
        json!({
            "sizes": {"type": "object", "title": "Sizes",
                "additionalProperties": {"type": "integer", "minimum": 0}},
            "flags": {"type": "object", "title": "Flags",
                "additionalProperties": {"type": "boolean"}}
        }),
        (json!({}), json!({})),
    );
    bench.values_page("/sizes");
    bench.open_sheet("/sizes");
    bench.name("z");
    bench.fill(0, "0");
    bench.add();
    bench.values_page("/flags");
    bench.open_sheet("/flags");
    bench.name("f");
    // On, then Off below it.
    bench.pick(0, 1);
    bench.add();
    assert_eq!(bench.change_at("/sizes/z"), Some(EditAction::Set(json!(0))));
    assert_eq!(
        bench.change_at("/flags/f"),
        Some(EditAction::Set(json!(false)))
    );
    let planned = bench.review();
    assert_eq!(
        by_path(&planned.edits),
        [
            set_at("/flags/f", json!(false)),
            set_at("/sizes/z", json!(0))
        ]
    );
    assert!(bench.applies().is_empty());
}

/// A key added inside a map that sits in a saved entry is one Set at its
/// own escaped address there; the entry's other keys are untouched.
#[test]
fn recorder_sheet_key_in_a_nested_map_is_one_set_at_its_escaped_address() {
    let mut bench = sheet_bench(
        json!({"providers": {"type": "object", "title": "Providers",
        "additionalProperties": {"type": "object", "properties": {
            "limits": {"type": "object", "title": "Limits",
                "additionalProperties": {"type": "integer", "title": "Limit"}}
        }}}}),
        (
            json!({"providers": {"p": {"limits": {"x": 1}}}}),
            json!({"/providers/p/limits/x": "user"}),
        ),
    );
    let map = "/providers/p/limits";
    bench.values_page(map);
    bench.open_sheet(map);
    bench.name("a/b~c");
    bench.fill(0, "7");
    bench.add();
    let path = "/providers/p/limits/a~1b~0c";
    assert_eq!(bench.change_at(path), Some(EditAction::Set(json!(7))));
    assert_eq!(bench.change_at("/providers/p/limits/x"), None);
    assert_eq!(bench.held().len(), 1);
    let planned = bench.review();
    assert_eq!(planned.edits, json!([set_at(path, json!(7))]));
    assert!(bench.applies().is_empty());
}

/// A table's new row waits for a valid value in every column, then is one
/// Set in each column, at the row's name.
#[test]
fn recorder_sheet_table_row_is_one_set_in_each_column() {
    let column = |title: &str, least: u64| {
        json!({"type": "object", "title": title, "x-ck-table": "caps",
            "patternProperties": {"^.+$": {"type": "integer", "minimum": least}}})
    };
    let mut bench = sheet_bench(
        json!({"rpm": column("Requests", 0), "tpm": column("Tokens", 1)}),
        (
            json!({"rpm": {"x": 5}, "tpm": {"x": 7}}),
            json!({"/rpm/x": "user", "/tpm/x": "user"}),
        ),
    );
    bench.values_page("/rpm");
    bench.open_sheet("/rpm");
    bench.name("y");
    bench.fill(0, "0");
    assert!(!sheet_ready(&bench.rt), "every column needs its value");
    bench.fill(1, "0");
    bench.refused("Must be at least 1.");
    bench.fill(1, "4");
    bench.add();
    assert_eq!(bench.change_at("/rpm/y"), Some(EditAction::Set(json!(0))));
    assert_eq!(bench.change_at("/tpm/y"), Some(EditAction::Set(json!(4))));
    assert_eq!(bench.held().len(), 2);
    let planned = bench.review();
    assert_eq!(
        by_path(&planned.edits),
        [set_at("/rpm/y", json!(0)), set_at("/tpm/y", json!(4))]
    );
    assert!(bench.applies().is_empty());
}

/// An item added to a list inside an entry. Under a saved entry it is the
/// list's own Set. Under an entry made on the sheet earlier in this draft
/// it folds into that entry's one Set, so Review sends one edit for each
/// entry and none for the list inside the new one.
#[test]
fn recorder_sheet_item_in_an_entry_s_list_is_held_by_the_edit_that_writes_it() {
    let mut bench = sheet_bench(
        json!({"rules": {"type": "object", "title": "Rules",
        "additionalProperties": {"type": "object", "title": "Rule", "properties": {
            "hosts": {"type": "array", "title": "Hosts", "items": {"type": "string"}}
        }}}}),
        (
            json!({"rules": {"web": {"hosts": ["x"]}}}),
            json!({"/rules/web/hosts": "user"}),
        ),
    );
    bench.values_page("/rules/web/hosts");
    bench.open_sheet("/rules/web/hosts");
    bench.fill(0, "y");
    bench.add();
    assert_eq!(
        bench.change_at("/rules/web/hosts"),
        Some(EditAction::Set(json!(["x", "y"])))
    );

    bench.values_page("/rules");
    bench.open_sheet("/rules");
    bench.name("new");
    bench.add();
    assert_eq!(
        bench.change_at("/rules/new"),
        Some(EditAction::Set(json!({})))
    );
    bench.values_page("/rules/new/hosts");
    bench.open_sheet("/rules/new/hosts");
    bench.fill(0, "a");
    bench.add();
    assert_eq!(
        bench.change_at("/rules/new"),
        Some(EditAction::Set(json!({"hosts": ["a"]})))
    );
    assert_eq!(bench.held().len(), 2, "one edit for each entry");
    let planned = bench.review();
    assert_eq!(
        by_path(&planned.edits),
        [
            set_at("/rules/new", json!({"hosts": ["a"]})),
            set_at("/rules/web/hosts", json!(["x", "y"]))
        ]
    );
    assert!(bench.applies().is_empty());
}

/// A new entry whose optional model and folder have defaults, beside an
/// ordinary field: the sheet shows only the ordinary field, and the entry
/// staged holds exactly what the sheet showed, no model and no folder.
#[test]
fn recorder_sheet_entry_leaves_out_its_hidden_chooser_fields() {
    let mut bench = sheet_bench(
        json!({"agents": {"type": "object", "title": "Agents",
        "additionalProperties": {"type": "object", "title": "Agent", "properties": {
            "model": {"type": "string", "title": "Model", "x-ck-kind": "model_ref",
                "default": "p/m"},
            "folder": {"type": "string", "title": "Folder", "x-ck-kind": "path",
                "x-ck-path": "folder", "default": "/srv"},
            "size": {"type": "integer", "title": "Size"}
        }}}}),
        (json!({}), json!({})),
    );
    bench.values_page("/agents");
    bench.open_sheet("/agents");
    assert!(bench.shows("Size"));
    assert!(!bench.shows("Model") && !bench.shows("Folder"));
    bench.name("a");
    bench.fill_labelled("Size", "2");
    bench.add();
    assert_eq!(
        bench.change_at("/agents/a"),
        Some(EditAction::Set(json!({"size": 2})))
    );
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([set_at("/agents/a", json!({"size": 2}))])
    );
    assert!(bench.applies().is_empty());
}

/// A map holding a key the module ships: that key's name is taken, said
/// with the existing words, and a new key is staged alone, never with the
/// inherited one.
#[test]
fn recorder_sheet_key_beside_an_inherited_key_is_staged_alone() {
    let inherited = (
        json!({"m": {"default": 65}}),
        json!({"/m/default": "default"}),
    );
    let mut bench = sheet_bench_over(
        json!({"m": {"type": "object", "title": "Thresholds", "default": {"default": 65},
            "additionalProperties": {"type": "integer", "title": "Threshold"}}}),
        inherited.clone(),
        inherited,
    );
    bench.values_page("/m");
    bench.open_sheet("/m");
    bench.name("default");
    bench.fill(0, "70");
    bench.refused(&words::duplicate_name("default"));
    bench.name("x");
    bench.add();
    assert_eq!(bench.change_at("/m/x"), Some(EditAction::Set(json!(70))));
    assert_eq!(bench.change_at("/m/default"), None);
    assert_eq!(bench.held().len(), 1);
    let planned = bench.review();
    assert_eq!(planned.edits, json!([set_at("/m/x", json!(70))]));
    assert!(bench.applies().is_empty());
}

/// Maps whose names the sheet refuses: a name already there, one that
/// breaks the map's own rule for names (said in words, never as the rule
/// itself), and one made only of spaces. Add waits for each, and Escape
/// leaves the draft absent. A name with spaces around its words is kept
/// exactly as typed, at its own address.
#[test]
fn recorder_sheet_names_taken_against_the_rule_or_blank_are_refused() {
    let mut bench = sheet_bench(
        json!({
            "m": {"type": "object", "title": "Keys",
                "patternProperties": {"^key-": {"type": "string", "title": "Text"}}},
            "free": {"type": "object", "title": "Free",
                "additionalProperties": {"type": "integer", "title": "Count"}}
        }),
        (
            json!({"m": {"key-a": "v"}, "free": {"a": 1}}),
            json!({"/m/key-a": "user", "/free/a": "user"}),
        ),
    );
    bench.values_page("/m");
    bench.open_sheet("/m");
    bench.fill(0, "w");
    bench.name("key-a");
    bench.refused(&words::duplicate_name("key-a"));
    bench.name("no-match");
    bench.refused(words::NAME_PATTERN);
    assert!(!bench.shows("^key-"), "the rule is never shown as written");
    bench.escape();
    assert_eq!(bench.draft(), None);

    bench.values_page("/free");
    bench.open_sheet("/free");
    bench.fill(0, "2");
    bench.name(" \t ");
    assert!(!sheet_ready(&bench.rt), "a name of spaces is blank");
    bench.name(" spaced name ");
    bench.add();
    let path = "/free/ spaced name ";
    assert_eq!(bench.change_at(path), Some(EditAction::Set(json!(2))));
    assert_eq!(bench.held().len(), 1);
    let planned = bench.review();
    assert_eq!(planned.edits, json!([set_at(path, json!(2))]));
    assert!(bench.applies().is_empty());
}

/// A new entry's field required by `x-ck-required` alone, or by the
/// schema's own `required`, holds back Add until it is given, in the same
/// way. Once given, each entry is one Set, and Review asks for both as
/// staged.
#[test]
fn recorder_sheet_required_fields_hold_back_add_however_they_are_marked() {
    let entry = |required: Value, marked: bool| {
        json!({"type": "object", "title": "Entries", "additionalProperties": {
        "type": "object", "title": "Entry", "required": required, "properties": {
            "x": {"type": "integer", "title": "X", "x-ck-required": marked},
            "y": {"type": "integer", "title": "Y"}
        }}})
    };
    let mut bench = sheet_bench(
        json!({"a": entry(json!([]), true), "b": entry(json!(["x"]), false)}),
        (json!({}), json!({})),
    );
    for map in ["/a", "/b"] {
        bench.values_page(map);
        bench.open_sheet(map);
        bench.name("n");
        bench.fill_labelled("Y", "1");
        assert!(!sheet_ready(&bench.rt), "X is required at {map}");
        bench.fill_labelled("X", "2");
        bench.add();
    }
    let entry = json!({"x": 2, "y": 1});
    assert_eq!(
        bench.change_at("/a/n"),
        Some(EditAction::Set(entry.clone()))
    );
    assert_eq!(
        bench.change_at("/b/n"),
        Some(EditAction::Set(entry.clone()))
    );
    let planned = bench.review();
    assert_eq!(
        by_path(&planned.edits),
        [set_at("/a/n", entry.clone()), set_at("/b/n", entry)]
    );
    assert!(bench.applies().is_empty());
}

/// At project A, a list whose items only Everywhere may hold offers no Add
/// at all, and draws its items without controls. A list the project may
/// hold adds at the project's own layer.
#[test]
fn recorder_sheet_restricted_scope_offers_no_add_and_adds_at_its_own_layer() {
    let mut bench = Bench::new(Setup {
        key: DraftKey::new("a", Level::Project("A".into())),
        schema: json!({"type": "object", "properties": {
            "open": {"type": "array", "title": "Open", "items": {"type": "string"}},
            "closed": {"type": "array", "title": "Closed",
                "items": {"type": "string", "x-ck-layers": ["user"]}}
        }}),
        watch: project_watch(0, false),
        generation: 0,
        shown: (
            json!({"open": ["o"], "closed": ["c"]}),
            json!({"/open": "project", "/closed": "user"}),
        ),
        above: (json!({"closed": ["c"]}), json!({"/closed": "user"})),
    });
    bench.values_page("/closed");
    let item = fields::row_key(pane_id(&bench.rt.state), "/closed/0");
    wait_for(&mut bench.rt, |rt| rect_of(rt, &item).is_some());
    assert!(
        rect_of(&bench.rt, &value(&bench.rt, "/closed")).is_none(),
        "no Add where the project may hold no item"
    );
    assert!(!bench.shows(alfonso_core::panes::settings::editing::sheet_view::OPEN));

    bench.values_page("/open");
    bench.open_sheet("/open");
    bench.fill(0, "p");
    bench.add();
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([{"module_id": "a", "layer": "project", "project_id": "A",
            "path": "/open", "set": ["o", "p"]}])
    );
    assert!(bench.applies().is_empty());
}

/// The settings read again at a newer generation, with the same values,
/// while a sheet opened over no draft is filled in: its Add stages
/// nothing and the sheet says the setting changed, keeping its words.
/// Opened again, the sheet adds, and Review asks from the newer
/// generation.
#[test]
fn recorder_sheet_opened_before_a_newer_reading_adds_nothing_until_reopened() {
    let shown = (json!({"tags": ["a"]}), json!({"/tags": "user"}));
    let mut bench = sheet_bench(
        json!({"tags": {"type": "array", "title": "Tags", "items": {"type": "string"}}}),
        shown.clone(),
    );
    bench.values_page("/tags");
    bench.open_sheet("/tags");
    bench.fill(0, "b");
    assert!(sheet_ready(&bench.rt));
    bench.resync(module_watch("demo", 1, false));
    bench.read(1, shown, (json!({}), json!({})));
    let changed = alfonso_core::panes::settings::editing::latch::CHANGED;
    bench.refused(changed);
    // Return in the box is Add's own key: it stages nothing.
    let field = sheet_value(&mut bench.rt, 0);
    super::edits::focus(&mut bench.rt, &field);
    push(&mut bench.rt, Key::Enter);
    assert!(sheet_open(&bench.rt));
    assert_eq!(bench.draft(), None);
    assert!(
        bench
            .rt
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(&field) && e.text.as_deref() == Some("b")),
        "the sheet keeps what was typed"
    );
    bench.escape();
    bench.open_sheet("/tags");
    assert!(!bench.shows(changed));
    bench.fill(0, "b");
    bench.add();
    let planned = bench.review();
    assert_eq!(planned.bases, BTreeMap::from([("demo".into(), 1)]));
    assert_eq!(planned.edits, json!([set_at("/tags", json!(["a", "b"]))]));
    assert!(bench.applies().is_empty());
}

/// Two windows, each with its own sheet on the same list. A's Add stages
/// its item; B's sheet, whose list changed under it, then stages nothing
/// and says so, keeping B's words. Opened again in B, it adds after A's
/// item, and Review asks for the one list with both.
#[test]
fn recorder_sheet_in_two_windows_each_keeps_its_own_words_and_adds_once() {
    let mut bench = sheet_bench(
        json!({"tags": {"type": "array", "title": "Tags", "items": {"type": "string"}}}),
        (json!({"tags": ["a"]}), json!({"/tags": "user"})),
    );
    bench.values_page("/tags");
    bench.rt.update(crate::windows::new_window);
    let keys = bench.rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "one window beside A");
    let b = keys[0].to_owned();
    let page = Page::Values("demo".into(), "/tags".into());
    let in_b = |bench: &mut Bench, act: &mut dyn FnMut(&mut Runtime<App>)| {
        bench
            .rt
            .with_window(&b, |window| act(window))
            .expect("B is open");
    };
    in_b(&mut bench, &mut |window| {
        settle(window, 1);
        let page = page.clone();
        window.update(move |s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
            let pane = settings_pane(s, tx.window_key()).expect("B shows Settings");
            go(s, pane, page, tx);
        });
        settle(window, 3);
    });
    bench.answer_reads();
    bench.open_sheet("/tags");
    bench.fill(0, "from-a");
    let open_in_b = |window: &mut Runtime<App>| {
        let pane = settings_pane(&window.state, Some(b.as_str())).expect("B shows Settings");
        let add = fields::control_key(pane, "/tags");
        enter(window, &add);
        wait_for(window, |window| {
            window.elements().iter().any(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("settings-add-value-"))
            })
        });
        let field = sheet_value(window, 0);
        type_over(window, &field, "from-b");
    };
    in_b(&mut bench, &mut |window| open_in_b(window));
    assert_eq!(bench.draft(), None, "two open sheets are no edit");
    bench.add();
    let a_added = json!(["a", "from-a"]);
    assert_eq!(
        bench.change_at("/tags"),
        Some(EditAction::Set(a_added.clone()))
    );
    let changed = alfonso_core::panes::settings::editing::latch::CHANGED;
    in_b(&mut bench, &mut |window| {
        settle(window, 2);
        let says = window
            .elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref().is_some_and(|text| text.contains(changed)));
        assert!(says, "B's sheet says the list changed");
        assert!(!sheet_ready(window), "B's Add waits");
        let field = sheet_value(window, 0);
        push(window, Key::Enter);
        assert!(
            window
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(&field) && e.text.as_deref() == Some("from-b")),
            "B keeps its own words"
        );
    });
    assert_eq!(bench.change_at("/tags"), Some(EditAction::Set(a_added)));
    in_b(&mut bench, &mut |window| {
        push(window, Key::Escape);
        crate::dialog::discard::let_go(window);
        open_in_b(window);
        assert!(sheet_ready(window));
        enter(window, SHEET_ADD);
    });
    settle(&mut bench.rt, 2);
    let both = json!(["a", "from-a", "from-b"]);
    assert_eq!(
        bench.change_at("/tags"),
        Some(EditAction::Set(both.clone()))
    );
    let planned = bench.review();
    assert_eq!(planned.edits, json!([set_at("/tags", both)]));
    assert!(bench.applies().is_empty());
}

/// A draft made at generation 0, and the settings read again at 1 with
/// nothing held against the change: the sheet opens over both and its
/// Add stages as a change on the page does, leaving the draft at 0 and
/// sending nothing. Review then asks from generation 0, the draft's own;
/// nothing rebases it on its own.
#[test]
fn recorder_sheet_add_over_an_older_draft_stages_without_a_rebase() {
    let shown = (
        json!({"limit": 1, "tags": ["a"]}),
        json!({"/limit": "user", "/tags": "user"}),
    );
    let mut bench = sheet_bench(
        json!({
            "limit": {"type": "integer", "title": "Limit"},
            "tags": {"type": "array", "title": "Tags", "items": {"type": "string"}}
        }),
        shown.clone(),
    );
    bench.values_page("/tags");
    bench.stage("/limit", EditAction::Set(json!(2)));
    bench.resync(module_watch("demo", 1, false));
    bench.read(1, shown, (json!({}), json!({})));
    let key = bench.key.clone();
    let shown_generation = |bench: &Bench| {
        let data = &bench.rt.state.data;
        Driver::level_reads(data)
            .shown(&data.settings, &key)
            .map(|show| show.base_generation)
    };
    assert_eq!(shown_generation(&bench), Some(1));
    assert_eq!(bench.draft().map(|draft| draft.base_generation()), Some(0));
    let sent = bench.writes().len();
    bench.open_sheet("/tags");
    bench.fill(0, "b");
    bench.add();
    assert_eq!(
        bench.change_at("/tags"),
        Some(EditAction::Set(json!(["a", "b"])))
    );
    assert_eq!(bench.draft().map(|draft| draft.base_generation()), Some(0));
    assert_eq!(bench.writes().len(), sent, "adding sends nothing");
    let planned = bench.review();
    assert_eq!(planned.bases, BTreeMap::from([("demo".into(), 0)]));
    assert_eq!(
        by_path(&planned.edits),
        [
            set_at("/limit", json!(2)),
            set_at("/tags", json!(["a", "b"]))
        ]
    );
    assert!(bench.applies().is_empty());
}

/// Where a new entry needs an editor the sheet doesn't have, its Add item…
/// is drawn but disabled, with the reason beside it: a map of lists, a map
/// whose new value is a map, maps whose new value is a file or folder, a
/// model, a sign-in or JSON, and maps whose new entry requires one of
/// those. Nothing opens, nothing is staged or sent, and each saved entry
/// can still be read and removed with the remove button on its row.
#[test]
fn recorder_sheet_opener_needing_a_separate_editor_is_drawn_disabled_with_its_reason() {
    let requires = |member: Value| {
        json!({"type": "object", "title": "Entries", "additionalProperties": {
            "type": "object", "required": ["v"],
            "properties": {"v": member, "n": {"type": "integer"}}}})
    };
    let map_of =
        |value: Value| json!({"type": "object", "title": "Entries", "additionalProperties": value});
    let path = json!({"type": "string", "x-ck-kind": "path", "x-ck-path": "folder"});
    let model = json!({"type": "string", "x-ck-kind": "model_ref"});
    let mut bench = sheet_bench(
        json!({
            "lists": map_of(json!({"type": "array", "items": {"type": "string"}})),
            "maps": map_of(json!({"type": "object", "additionalProperties": {"type": "integer"}})),
            "paths": map_of(path.clone()),
            "models": map_of(model.clone()),
            "keys": map_of(json!({"type": "object", "x-ck-kind": "credential_ref"})),
            "json": map_of(json!({"type": "object", "x-ck-kind": "json"})),
            "needs_path": requires(path),
            "needs_model": requires(model)
        }),
        (
            json!({"lists": {"a": ["xyz-host"]}, "maps": {"a": {"k": 1}},
                "paths": {"a": "/srv-folder"}}),
            json!({"/lists/a": "user", "/maps/a": "user", "/paths/a": "user"}),
        ),
    );
    let reason = alfonso_core::panes::settings::editing::complete_add::NEEDS_SEPARATE_EDITOR;
    for map in [
        "/lists",
        "/maps",
        "/paths",
        "/models",
        "/keys",
        "/json",
        "/needs_path",
        "/needs_model",
    ] {
        bench.values_page(map);
        let opener = value(&bench.rt, map);
        wait_for(&mut bench.rt, |rt| rect_of(rt, &opener).is_some());
        let face = bench
            .rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&opener) && !e.exiting)
            .expect("the opener is drawn");
        assert!(face.disabled, "{map}'s Add item… is disabled");
        assert_eq!(face.description.as_deref(), Some(reason), "at {map}");
        assert!(bench.shows(reason), "the reason stands beside it at {map}");
        let at = rect_of(&bench.rt, &opener).unwrap();
        click(&mut bench.rt, at);
        settle(&mut bench.rt, 2);
        assert!(!sheet_open(&bench.rt), "nothing opens at {map}");
        assert_eq!(bench.draft(), None);
    }
    assert!(bench.writes().is_empty(), "nothing is sent");
    let pane = pane_id(&bench.rt.state);
    // Each saved entry still reads as its row reads it today: a list by
    // its count, a map as written, a folder by its path. Each key keeps
    // its remove button, a key whose value is a map too, and the sheet
    // changes none of them.
    for (map, saved) in [
        ("/lists", "1 value"),
        ("/maps", r#"{"k":1}"#),
        ("/paths", "/srv-folder"),
    ] {
        bench.values_page(map);
        let row = fields::row_key(pane, &format!("{map}/a"));
        wait_for(&mut bench.rt, |rt| rect_of(rt, &row).is_some());
        assert!(bench.shows(saved), "{map}'s entry reads {saved}");
        let bin = format!("settings-remove-{pane}-{map}/a");
        enter(&mut bench.rt, &bin);
        assert_eq!(
            bench.change_at(&format!("{map}/a")),
            Some(EditAction::Remove)
        );
    }
}

// Automations' websites, reached as a person reaches them: the list's own
// page, its "Add a website…", the sheet, and the items typed over or
// removed on the page. Each test reads the draft itself, then what Review
// asks for; nothing is ever approved.

const HOSTS: &str = "/flow_install/net_hosts";
/// A website saved before the rule that it doesn't keep: it has capitals.
const BAD: &str = "Bad.Example";
const OK: &str = "ok.example";
const INVALID_HOST: &str =
    "Enter a lowercase host name, such as api.example.com. Leave out https://, ports and paths.";

/// Basal's schema as the settings census pinned it.
fn basal_schema() -> Value {
    serde_json::from_slice(include_bytes!(
        "../../../fixtures/settings-census/basal.schema.json"
    ))
    .unwrap()
}

/// A change made to Basal's list of websites in its pinned schema.
type ListChange = fn(&mut Value);

/// Basal's pinned schema with `change` made to its list of websites.
fn basal_with(change: ListChange) -> Value {
    let mut raw = basal_schema();
    change(
        raw.pointer_mut("/properties/flow_install/properties/net_hosts")
            .unwrap(),
    );
    raw
}

/// Everywhere's draft of `module` with `schema` for its schema and the
/// websites `hosts` saved at Everywhere, at generation 0.
fn websites_in(module: &str, schema: Value, hosts: Value) -> Bench {
    Bench::new(Setup {
        key: DraftKey::new(module, Level::User),
        schema,
        watch: module_watch(module, 0, false),
        generation: 0,
        shown: saved_hosts(hosts),
        above: (json!({}), json!({})),
    })
}

/// Basal's websites with `hosts` saved.
fn websites(hosts: Value) -> Bench {
    websites_in("basal", basal_schema(), hosts)
}

/// The level's read with the websites `hosts` saved at Everywhere.
fn saved_hosts(hosts: Value) -> (Value, Value) {
    (
        json!({"flow_install": {"net_hosts": hosts}}),
        json!({"/flow_install/net_hosts": "user"}),
    )
}

/// The one Everywhere edit of Basal's websites, as the plan request
/// writes it.
fn hosts_set(hosts: Value) -> Value {
    json!({"module_id": "basal", "layer": "user", "path": HOSTS, "set": hosts})
}

/// What the sheet's value box `at` holds.
fn sheet_text(rt: &mut Runtime<App>, at: usize) -> Option<String> {
    let field = sheet_value(rt, at);
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(&field) && !e.exiting)
        .and_then(|e| e.text)
}

impl Bench {
    /// Opens the module's own page, and answers the level's read again
    /// if the page asks for it.
    fn module_page(&mut self) {
        let page = Page::Module(self.key.module_id.clone());
        self.rt.update(move |s, tx| go(s, pane_id(s), page, tx));
        settle(&mut self.rt, 3);
        self.answer_reads();
    }

    /// Types `text` over the website at `index` on the list's page.
    fn type_host(&mut self, index: usize, text: &str) {
        let field = value(&self.rt, &join(HOSTS, &index.to_string()));
        type_over(&mut self.rt, &field, text);
        settle(&mut self.rt, 2);
    }

    /// Presses the remove button of the website at `index` on the list's
    /// page.
    fn remove_host(&mut self, index: usize) {
        let pane = pane_id(&self.rt.state);
        enter(
            &mut self.rt,
            &format!("settings-item-remove-{pane}-{HOSTS}/{index}"),
        );
        settle(&mut self.rt, 2);
    }

    /// The draft holds `hosts` for the list, held for the plan, with no
    /// issue, so Review may ask for it.
    #[track_caller]
    fn admitted(&self, hosts: Value) {
        let draft = self.draft().expect("a draft");
        assert_eq!(
            draft.change_at(HOSTS),
            Some(&EditAction::Set(hosts.clone()))
        );
        assert!(draft.issues().is_empty(), "no issue: {:?}", draft.issues());
        assert!(
            draft
                .held()
                .iter()
                .any(|edit| edit.path == HOSTS && edit.action == EditAction::Set(hosts.clone())),
            "the list is held for the plan"
        );
        assert!(
            self.rt
                .state
                .data
                .settings
                .draft_plan_inputs(&self.key)
                .is_some(),
            "Review may ask for it"
        );
    }

    /// The draft's one issue, on the list, says `reason` about the website
    /// at `index`, which the page says too. The list stays out of the plan
    /// and Review can't be asked for.
    #[track_caller]
    fn withheld(&self, index: usize, reason: &str) {
        let draft = self.draft().expect("a draft");
        let Some(issue) = draft.issues().get(HOSTS) else {
            panic!("expected an issue on the list, found {:?}", draft.issues());
        };
        assert_eq!(
            (issue.path.as_str(), issue.reason.as_str()),
            (join(HOSTS, &index.to_string()).as_str(), reason)
        );
        assert_eq!(draft.issues().len(), 1);
        assert!(draft.held().is_empty(), "the list stays out of the plan");
        assert!(
            self.rt
                .state
                .data
                .settings
                .draft_plan_inputs(&self.key)
                .is_none(),
            "no Review while it holds"
        );
        assert!(self.shows(reason), "the page says {reason:?}");
    }
}

/// The page offers "Add a website…"; the sheet says the website's own
/// words, refuses a text that isn't a plain host name and one already
/// listed, and its Add holds the whole list: the saved website as it was
/// and the new one at its end. Review asks for exactly that list.
#[test]
fn recorder_website_add_is_the_whole_list_in_one_set() {
    let mut bench = websites(json!([OK]));
    bench.values_page(HOSTS);
    assert!(bench.shows("Add a website…"));
    assert!(!bench.shows("Add item…"));
    bench.open_sheet(HOSTS);
    for words in [
        "Add a website",
        "Website name",
        "Use the exact host name, without https:// or a path.",
        "After you apply this change, automations can reach this website without asking you first.",
        "Add website",
    ] {
        assert!(bench.shows(words), "the sheet says {words:?}");
    }
    assert!(!sheet_ready(&bench.rt), "an empty box is no website");
    bench.fill(0, "https://api.example.com/v1");
    bench.refused(INVALID_HOST);
    bench.fill(0, OK);
    bench.refused(&words::duplicate_name(OK));
    assert!(!bench.shows(INVALID_HOST));
    bench.fill(0, "api.example.com");
    assert!(!bench.shows(INVALID_HOST));
    bench.add();
    let whole = json!([OK, "api.example.com"]);
    bench.admitted(whole.clone());
    assert_eq!(bench.held().len(), 1);
    let planned = bench.review();
    assert_eq!(planned.edits, json!([hosts_set(whole)]));
    assert!(bench.applies().is_empty());
}

/// Names at the bounds of a label (63 and 64 bytes) and of the whole name
/// (253 and 254), names that would read as addresses, and names a person
/// might paste with something around them. Each is judged exactly as
/// typed and never rewritten, and the longest name goes in byte for byte.
#[test]
fn recorder_website_names_are_judged_at_their_bounds_exactly_as_typed() {
    let label = |c: char, len: usize| c.to_string().repeat(len);
    let three = format!("{}.{}.{}", label('a', 63), label('b', 63), label('c', 63));
    let longest = format!("{three}.{}", label('d', 61));
    let too_long = format!("{three}.{}", label('d', 62));
    assert_eq!((longest.len(), too_long.len()), (253, 254));
    let mut bench = websites(json!([]));
    bench.values_page(HOSTS);
    bench.open_sheet(HOSTS);
    let refused = [
        label('a', 64),
        format!("{}.example", label('a', 64)),
        too_long,
        "123".into(),
        "0x".into(),
        "example.0xteam".into(),
        "example.0xff".into(),
        "example.123".into(),
        "192.0.2.1".into(),
        "[::1]".into(),
        "Api.example.com".into(),
        "API.EXAMPLE.COM".into(),
        " api.example.com".into(),
        "api.example.com ".into(),
        "api example.com".into(),
        "api.example.com.".into(),
        "https://api.example.com".into(),
        "api.example.com:443".into(),
        "api.example.com/path".into(),
        "*.example.com".into(),
    ];
    for name in &refused {
        bench.fill(0, name);
        bench.refused(INVALID_HOST);
        assert_eq!(
            sheet_text(&mut bench.rt, 0).as_deref(),
            Some(name.as_str()),
            "kept as typed"
        );
    }
    let taken = [
        label('a', 63),
        format!("{}.example", label('a', 63)),
        longest.clone(),
        "localhost".into(),
        "0xteam.example".into(),
        "a1.b2.example".into(),
        "123.example".into(),
    ];
    for name in &taken {
        bench.fill(0, name);
        assert!(sheet_ready(&bench.rt), "{name} is a website");
        assert!(!bench.shows(INVALID_HOST), "{name} says nothing");
    }
    bench.fill(0, &longest);
    bench.add();
    bench.admitted(json!([longest]));
    assert!(bench.writes().is_empty(), "nothing is sent");
}

/// The website's form is Automations' own list's alone. The same list in
/// another module, an item of a kind of its own and a list of numbers
/// open the generic sheet, which takes what their schema takes; a list of
/// choices opens it with a menu. None shows a box for a website.
#[test]
fn recorder_website_form_is_automations_own_and_other_lists_open_the_generic_sheet() {
    let generic = |bench: &mut Bench| {
        bench.values_page(HOSTS);
        assert!(bench.shows("Add item…") && !bench.shows("Add a website…"));
        bench.open_sheet(HOSTS);
        assert!(bench.shows("Add item"));
        assert!(!bench.shows("Website name") && !bench.shows("Add website"));
    };

    // Another module, the same schema and pointer: any text is taken.
    let mut bench = websites_in("demo", basal_schema(), json!([OK]));
    generic(&mut bench);
    bench.fill(0, "Not A Host");
    bench.add();
    assert_eq!(
        bench.change_at(HOSTS),
        Some(EditAction::Set(json!([OK, "Not A Host"])))
    );

    // An item of a kind of its own, in Basal.
    let mut bench = websites_in(
        "basal",
        basal_with(|list| list["items"]["x-ck-kind"] = json!("provider")),
        json!([OK]),
    );
    generic(&mut bench);
    bench.fill(0, "Not A Host");
    bench.add();
    assert_eq!(
        bench.change_at(HOSTS),
        Some(EditAction::Set(json!([OK, "Not A Host"])))
    );

    // A list of numbers.
    let mut bench = websites_in(
        "basal",
        basal_with(|list| list["items"]["type"] = json!("integer")),
        json!([1]),
    );
    generic(&mut bench);
    bench.fill(0, "api.example.com");
    bench.refused("Must be a whole number.");
    bench.fill(0, "7");
    bench.add();
    assert_eq!(bench.change_at(HOSTS), Some(EditAction::Set(json!([1, 7]))));

    // A list of choices: a menu, never a box.
    let mut bench = websites_in(
        "basal",
        basal_with(|list| list["items"]["enum"] = json!(["a.example", "b.example"])),
        json!([]),
    );
    generic(&mut bench);
    bench.refused(words::CHOOSE);
    bench.pick(0, 0);
    bench.add();
    assert_eq!(
        bench.change_at(HOSTS),
        Some(EditAction::Set(json!(["a.example"])))
    );
    assert!(bench.writes().is_empty(), "nothing is sent");
}

/// A list of folders or of models adds through its own chooser, and a
/// list of objects is only read: none of them offers the website's form
/// or the generic sheet, and nothing is staged.
#[test]
fn recorder_website_form_never_reaches_a_chooser_or_read_only_list() {
    let variants: [(&str, ListChange); 3] = [
        ("folders", |list| {
            list["items"]["x-ck-kind"] = json!("path");
            list["items"]["x-ck-path"] = json!("folder");
        }),
        ("models", |list| {
            list["items"]["x-ck-kind"] = json!("model_ref");
        }),
        ("objects", |list| list["items"] = json!({"type": "object"})),
    ];
    for (variant, change) in variants {
        let mut bench = websites_in("basal", basal_with(change), json!([]));
        bench.values_page(HOSTS);
        // The list's own page is drawn, with its sentence.
        wait_for(&mut bench.rt, |rt| {
            rt.elements().iter().any(|e| {
                e.text.as_deref().is_some_and(|text| {
                    text.contains("Exact net.fetch hosts eligible for installation")
                })
            })
        });
        // A chooser's own Add stands where the sheet's would; a list that
        // is only read has none.
        let control = value(&bench.rt, HOSTS);
        assert_eq!(
            rect_of(&bench.rt, &control).is_some(),
            variant != "objects",
            "{variant}"
        );
        for words in ["Add a website…", "Add item…", "Website name"] {
            assert!(!bench.shows(words), "{variant} never say {words:?}");
        }
        assert!(!sheet_open(&bench.rt), "{variant}");
        assert_eq!(bench.draft(), None, "{variant}");
        assert!(bench.writes().is_empty(), "{variant}");
    }
}

/// A website saved before the rule, which the rule would refuse, stays
/// exactly as saved and says nothing. A valid Add beside it holds the
/// whole list with it byte for byte, and it can be removed. Typed over on
/// the page it is judged like any new website: refused while it isn't
/// one, which keeps the list and Review back, and taken once it is. A
/// saved website typed over into one that isn't is refused too.
#[test]
fn recorder_website_saved_non_host_stays_as_saved_and_is_judged_once_changed() {
    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    assert!(bench.shows(BAD));
    assert!(!bench.shows(INVALID_HOST), "a saved website says nothing");
    bench.open_sheet(HOSTS);
    bench.fill(0, "new.example");
    bench.add();
    let whole = json!([BAD, OK, "new.example"]);
    bench.admitted(whole.clone());
    let planned = bench.review();
    assert_eq!(planned.edits, json!([hosts_set(whole)]));
    assert!(bench.applies().is_empty());

    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.remove_host(0);
    bench.admitted(json!([OK]));
    let planned = bench.review();
    assert_eq!(planned.edits, json!([hosts_set(json!([OK]))]));

    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.type_host(0, "Still.Bad");
    bench.withheld(0, INVALID_HOST);
    bench.type_host(0, "bad.example");
    bench.admitted(json!(["bad.example", OK]));
    let planned = bench.review();
    assert_eq!(
        planned.edits,
        json!([hosts_set(json!(["bad.example", OK]))])
    );

    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.type_host(1, "Ok.Example");
    bench.withheld(1, INVALID_HOST);
    assert!(bench.writes().is_empty(), "nothing is sent");
}

/// Only a saved website still untouched where it stands is spared, and
/// that goes with the one saved item, never with its text: a removed
/// website lends its place to no new or changed one. Moving it keeps it,
/// a newer reading that still holds it keeps it, and one that no longer
/// holds it ends it.
#[test]
fn recorder_website_exemption_goes_with_the_saved_item_not_its_text() {
    // Removed, then added again on the sheet: refused.
    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.remove_host(0);
    bench.open_sheet(HOSTS);
    bench.fill(0, BAD);
    bench.refused(INVALID_HOST);
    bench.escape();
    bench.admitted(json!([OK]));

    // Removed, then the website left typed over into it: refused as a
    // website, not as one already listed.
    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.remove_host(0);
    bench.type_host(0, BAD);
    bench.withheld(0, INVALID_HOST);
    assert!(!bench.shows(&words::duplicate_name(BAD)));

    // The website before it removed, and the draft checked again on a
    // newer reading of the same settings: it stays, and Review asks for it.
    let mut bench = websites(json!([OK, BAD]));
    bench.values_page(HOSTS);
    bench.remove_host(0);
    bench.admitted(json!([BAD]));
    bench.resync(module_watch("basal", 1, false));
    bench.read(1, saved_hosts(json!([OK, BAD])), (json!({}), json!({})));
    bench.admitted(json!([BAD]));
    let planned = bench.review();
    assert_eq!(planned.edits, json!([hosts_set(json!([BAD]))]));
    assert!(bench.applies().is_empty());

    // Taken back to its default with the list's arrow, then added again:
    // refused.
    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.remove_host(0);
    bench.module_page();
    let arrow = format!("settings-reset-{}-{HOSTS}", pane_id(&bench.rt.state));
    enter(&mut bench.rt, &arrow);
    settle(&mut bench.rt, 2);
    assert_ne!(
        bench.change_at(HOSTS),
        Some(EditAction::Set(json!([OK]))),
        "the arrow replaced the list"
    );
    bench.values_page(HOSTS);
    bench.open_sheet(HOSTS);
    bench.fill(0, BAD);
    bench.refused(INVALID_HOST);
    bench.escape();

    // A newer reading whose saved list no longer holds it: judged.
    let mut bench = websites(json!([BAD, OK]));
    bench.values_page(HOSTS);
    bench.open_sheet(HOSTS);
    bench.fill(0, "new.example");
    bench.add();
    bench.admitted(json!([BAD, OK, "new.example"]));
    bench.resync(module_watch("basal", 1, false));
    bench.read(1, saved_hosts(json!([OK])), (json!({}), json!({})));
    bench.withheld(0, INVALID_HOST);
    assert!(bench.writes().is_empty(), "nothing is sent");
}

/// In a list kept in order, the saved website moved down keeps its place
/// in the plan, and a website added after it is judged alone.
#[test]
fn recorder_website_moved_saved_item_stays_spared() {
    let ordered = basal_with(|list| list["x-ck-ordered"] = json!(true));
    let mut bench = websites_in("basal", ordered, json!([BAD, OK]));
    bench.values_page(HOSTS);
    let pane = pane_id(&bench.rt.state);
    enter(&mut bench.rt, &fields::move_key(pane, HOSTS, 0, 1));
    settle(&mut bench.rt, 2);
    bench.admitted(json!([OK, BAD]));
    bench.open_sheet(HOSTS);
    bench.fill(0, "new.example");
    bench.add();
    let whole = json!([OK, BAD, "new.example"]);
    bench.admitted(whole.clone());
    let planned = bench.review();
    assert_eq!(planned.edits, json!([hosts_set(whole)]));
    assert!(bench.applies().is_empty());
}
