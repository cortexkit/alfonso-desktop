//! Joint proofs of the Settings editor, each in real windows drawn with no
//! screen. One module holds a provider's own account order and four models'
//! allowed consumers, every name with a slash and a tilde, which a JSON
//! pointer escapes as `~1` and `~0`. These are the two places an edit once
//! reached the wrong setting: a provider's order changed the top-level
//! order, and the models' lists opened as None. A person's whole way is
//! walked here: a list changed where it is, Back, a search across depths,
//! another scope, a second window and the review there, and the windows'
//! hold on a review and on an approval sent.
//!
//! The settings driver's requests are recorded, never sent, so nothing here
//! reads or changes the person's own settings, files or credentials. Each
//! plan reply keeps the envelope of a Subconscious sample pinned in
//! `fixtures/config-settings-v1` and is synthetic where it says so: it
//! names this module, these projects and the rows these edits make, under a
//! digest of its own. The pinned files are never changed.

use std::collections::BTreeMap;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::levels::{Half, Read};
use alfonso_core::panes::settings::review::{ApplyAnswer, Card, PlanId};
use alfonso_core::panes::spending::settings as limits;
use alfonso_core::wire::projects::Listing;
use alfonso_core::wire::settings::{Schema, Show, WatchEvent, decode_watch};
use rune::Env;
use serde_json::{Value, json};
use subc_client_rs::{CallError, ConfigPlanView};

use super::edits::{enter, focus, level_control, wait_for};
use super::nested::{eventually, page, shows};
use super::*;
use crate::dialog::settings_review::APPLY;
use crate::placement::WindowFile;
use crate::source::settings_reads::{
    plan_answer, take_level_apply, take_level_plan, take_registry, take_shows, take_watch,
};
use crate::state::{OPTIONS, Options};

macro_rules! pinned {
    ($name:literal) => {
        serde_json::from_slice::<Value>(include_bytes!(concat!(
            "../../../fixtures/config-settings-v1/",
            $name
        )))
        .unwrap()
    };
}

const MODULE: &str = "router";
/// The generation every read of the module answers at, and the settings
/// watch announces.
const GENERATION: u64 = 3;
const STUDIO: &str = "studio";
const BILLING: &str = "p-billing";
const WEBSITE: &str = "p-website";

/// The provider `anthropic/team~eu`'s entry and its own account order.
const PROVIDER: &str = "/providers/anthropic~1team~0eu";
const ORDER: &str = "/providers/anthropic~1team~0eu/accounts/order";
/// The account order every provider without one of its own falls back to.
const GLOBAL_ORDER: &str = "/accounts/order";
/// The four models' entries, each with the consumers its own list allows.
const MODELS: [(&str, &[&str]); 4] = [
    (
        "/models/anthropic~1claude~0opus-5-5",
        &["chat", "review", "plan", "code"],
    ),
    ("/models/openai~1gpt~05", &["chat"]),
    (
        "/models/meta~1llama~03~1instruct",
        &["prefrontal.sidekick", "chat"],
    ),
    ("/models/xai~1grok~04", &["prefrontal.mason"]),
];
const CLAUDE: &str = "/models/anthropic~1claude~0opus-5-5/only_for";
const LLAMA: &str = "/models/meta~1llama~03~1instruct/only_for";

/// The module's settings as its schema declares them: the top-level
/// account order, each provider's own order, and each model's allowed
/// consumers. Only the account orders keep their order on purpose, so only
/// their items move. Each group shows from the Advanced depth on.
fn schema() -> Schema {
    let order = json!({"type":"array", "title":"Preferred account order", "x-ck-ordered":true,
        "items":{"type":"string", "pattern":"^[a-z-]+$"}});
    let properties = json!({
        "accounts": {"type":"object", "title":"Accounts", "x-ck-level":"advanced",
            "properties":{"order": order.clone()}},
        "providers": {"type":"object", "title":"Providers", "x-ck-level":"advanced",
            "additionalProperties": {"type":"object", "properties": {
                "accounts": {"type":"object", "title":"Accounts", "properties":{"order": order}}
            }}},
        "models": {"type":"object", "title":"Models", "x-ck-key-kind":"model_ref",
            "x-ck-level":"advanced",
            "additionalProperties": {"type":"object", "properties": {
                "only_for": {"type":"array", "title":"Allowed consumers",
                    "items":{"type":"string"}}
            }}}
    });
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "joint",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The person's own settings file: a value in every place the schema
/// allows one, so a read or a change at the wrong place shows.
fn user() -> Value {
    json!({
        "accounts": {"order": ["global-a", "global-b"]},
        "providers": {
            "anthropic/team~eu": {"accounts": {"order": ["work", "personal"]}},
            "openai": {"accounts": {"order": ["team"]}}
        },
        "models": {
            "anthropic/claude~opus-5-5": {"only_for": ["chat", "review", "plan", "code"]},
            "openai/gpt~5": {"only_for": ["chat"]},
            "meta/llama~3/instruct": {"only_for": ["prefrontal.sidekick", "chat"]},
            "xai/grok~4": {"only_for": ["prefrontal.mason"]}
        }
    })
}

/// A project's own settings file: Website keeps an order of its own for
/// the provider; Billing's file is empty.
fn project_file(project: &str) -> Value {
    if project == WEBSITE {
        json!({"providers": {"anthropic/team~eu": {"accounts": {"order": ["website"]}}}})
    } else {
        json!({})
    }
}

/// What reading the module for `level` shows in `half`, through `project`
/// and `through` as the read asks: the person's own file, then a
/// workspace's (empty), then a project's own, each over the ones before.
/// Every leaf names the file that sets it, as `config.show` does.
fn show(level: &Level, half: Half, project: Option<&str>, through: Option<&str>) -> Show {
    let mut files = Vec::new();
    if !(*level == Level::User && half == Half::Above) {
        files.push(("user", user()));
    }
    if matches!(
        (level, half),
        (Level::Project(_), _) | (Level::Workspace(_), Half::Shown)
    ) {
        files.push(("workspace", json!({})));
    }
    // The shown half carries the level's own file.
    let own = match (level, half) {
        (Level::User, Half::Shown) => Some(json!({"layer": "user", "document": user()})),
        (Level::Workspace(id), Half::Shown) => {
            Some(json!({"layer": "workspace", "workspace_id": id, "document": {}}))
        }
        (Level::Project(id), Half::Shown) => {
            files.push(("project", project_file(id)));
            Some(json!({"layer": "project", "project_id": id, "document": project_file(id)}))
        }
        _ => None,
    };
    let mut effective = json!({});
    let mut sources = BTreeMap::new();
    for (layer, file) in &files {
        over(&mut effective, file);
        leaves(file, "", layer, &mut sources);
    }
    let layers: Vec<Value> = own.into_iter().collect();
    serde_json::from_value(json!({
        "module_id": MODULE, "project_id": project, "through": through,
        "base_generation": GENERATION, "effective": effective, "sources": sources,
        "layers": layers, "stamped": true, "pending_plan": null
    }))
    .unwrap()
}

/// The answer to `read` in `half`.
fn reply(read: &Read, half: Half) -> Show {
    let target = read.target(half);
    show(
        &read.key().level,
        half,
        target.project_id.as_deref(),
        target.through,
    )
}

/// Lays `top` over `under`: objects merge member by member, and any other
/// value of `top` replaces what is under it.
fn over(under: &mut Value, top: &Value) {
    match (under, top) {
        (Value::Object(under), Value::Object(top)) => {
            for (name, value) in top {
                over(under.entry(name.clone()).or_insert(Value::Null), value);
            }
        }
        (under, top) => *under = top.clone(),
    }
}

/// Names `layer` as the source of every leaf of `value` under `path`: each
/// member of a nonempty object, and each list, as one leaf.
fn leaves(value: &Value, path: &str, layer: &str, out: &mut BTreeMap<String, String>) {
    match value.as_object() {
        Some(members) if !members.is_empty() => {
            for (name, member) in members {
                leaves(member, &editing::join(path, name), layer, out);
            }
        }
        _ if path.is_empty() => {}
        _ => {
            out.insert(path.to_owned(), layer.to_owned());
        }
    }
}

/// A settings watch resync with the module adopted and managed here at its
/// generation, naming `pending` as a change waiting in its files.
fn watch(pending: Option<&str>) -> WatchEvent {
    let body = json!({"op": "config.watch", "event": "resync", "stamped": true, "modules": [{
        "module_id": MODULE, "status": "adopted", "gated": true,
        "approved_generation": GENERATION, "active_generation": GENERATION,
        "pending_plan": pending
    }]});
    decode_watch(&serde_json::to_vec(&body).unwrap())
        .unwrap()
        .unwrap()
}

/// The project registry: Billing and Website in the workspace Studio.
fn registry() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [{"workspaceId": STUDIO, "name": "Studio"}],
        "projects": [
            {"projectId": BILLING, "workspaceId": STUDIO, "name": "Billing"},
            {"projectId": WEBSITE, "workspaceId": STUDIO, "name": "Website"}
        ]
    }))
    .unwrap()
}

fn billing() -> Level {
    Level::Project(BILLING.into())
}

fn at(level: Level) -> DraftKey {
    DraftKey::new(MODULE, level)
}

fn values(path: &str) -> Page {
    Page::Values(MODULE.into(), path.into())
}

/// A synthetic digest, well formed, so the typed reply reads it and the
/// apply call would take it.
fn digest(n: u8) -> String {
    format!("sha256:{}", format!("{n:02x}").repeat(32))
}

/// What a press of Apply on the plan `digest` authorizes.
fn apply_of(digest: &str) -> Operation {
    Operation {
        kind: "config.apply",
        target: digest.to_owned(),
        choice: "Approve".into(),
    }
}

/// The `config.plan` view of the pinned exchange `exchange`, under the
/// synthetic digest `n`, with `change` made to it.
fn synthetic(exchange: Value, n: u8, change: impl FnOnce(&mut Value)) -> Value {
    let mut view = exchange["reply"]["view"].clone();
    view["digest"] = json!(digest(n));
    change(&mut view);
    view
}

/// One `fields` row of the module as Subconscious writes it.
fn row(project: Option<&str>, path: &str, old: (Value, &str), new: (Value, &str)) -> Value {
    json!({
        "module_id": MODULE, "project_id": project, "path": path,
        "old": {"kind": "value", "value": old.0}, "old_source": old.1,
        "new": {"kind": "value", "value": new.0}, "new_source": new.1,
        "apply": "live", "reasons": []
    })
}

/// Billing's own file of the module, as the recorded project edit's one
/// file write names a project's file: synthetic.
fn billing_file() -> Value {
    let mut file = pinned!("project-plan-edit-project.json")["reply"]["view"]["plan"]["changeset"]
        ["apply_plan"]["project_file_approvals"][0]
        .clone();
    file["target"]["module"] = json!(MODULE);
    file["target"]["project_id"] = json!(BILLING);
    file
}

/// The module's own file of the person's settings, as the recorded
/// Everywhere edit's one write names it: synthetic.
fn user_file() -> Value {
    let mut file =
        pinned!("plan-edit.json")["reply"]["view"]["plan"]["changeset"]["apply_plan"]["edit_plan"]
            ["write_back"][0]
            .clone();
    file["module_id"] = json!(MODULE);
    file
}

/// Billing's plan of `rows` on the recorded project edit's envelope: one
/// write of Billing's own file of the module, no file of the person's, and
/// Billing the one project it affects. Synthetic.
fn billing_plan(n: u8, rows: Value) -> Value {
    synthetic(pinned!("project-plan-edit-project.json"), n, |view| {
        let changeset = &mut view["plan"]["changeset"];
        changeset["fields"] = rows;
        changeset["affected_projects"] = json!([BILLING]);
        let apply = &mut changeset["apply_plan"];
        apply["project_file_approvals"] = json!([billing_file()]);
        apply["edit_plan"]["write_back"] = json!([]);
        apply["tuple_targets"] = json!([{"module": MODULE, "project": BILLING}]);
    })
}

/// Everywhere's plan of `rows` on the recorded Everywhere edit's envelope:
/// one write of the module's own file of the person's settings. Synthetic.
fn everywhere_plan(n: u8, rows: Value) -> Value {
    synthetic(pinned!("plan-edit.json"), n, |view| {
        view["plan"]["changeset"]["fields"] = rows;
        view["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"] = json!([user_file()]);
    })
}

/// The provider's order as the edits here change it.
fn reordered() -> Value {
    json!(["personal", "work"])
}

/// The one row reordering the provider's list makes: under Billing, a value
/// from Everywhere becomes Billing's own; under Everywhere, the person's
/// own value changes.
fn reorder_rows(project: Option<&str>) -> Value {
    let new_source = if project.is_some() { "project" } else { "user" };
    json!([row(
        project,
        ORDER,
        (json!(["work", "personal"]), "user"),
        (reordered(), new_source)
    )])
}

/// Whether `call` asks Subconscious to plan, apply or give back a change:
/// the requests only the person may cause.
fn writes(call: &Request) -> bool {
    matches!(
        call,
        Request::LevelPlan { .. } | Request::LevelApply { .. } | Request::Discard(_)
    )
}

/// `edits` as the `config.plan` call writes them, in the order of their
/// paths.
fn by_path(mut edits: Value) -> Value {
    edits
        .as_array_mut()
        .unwrap()
        .sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    edits
}

/// Window A, and window B once it is open, on the module's Settings pages:
/// one runtime as the app's own start makes it, linked, each window's gate
/// settled, every settings request recorded and none sent.
struct Joint {
    rt: Runtime<App>,
    /// Whether the first window is still open.
    a_open: bool,
    /// The second window's key, while it is open.
    b: Option<String>,
    /// Requests already looked through for reads to answer.
    seen: usize,
}

impl Joint {
    /// A on the module's page under Billing, at the Expert depth, its
    /// reads answered. The settings watch names `pending` as a change
    /// waiting in the module's files, if any.
    fn new(pending: Option<&str>) -> Self {
        let _ = OPTIONS.set(Options {
            sample: true,
            ..Options::default()
        });
        crate::windows::let_tests_open_windows();
        let file = WindowFile::chosen(None, Vec::new());
        let app = crate::placement::start(crate::app(), file, &[], false);
        let mut rt = app.headless_runtime((1728., 1080.), Env::new(false, 1.));
        rt.set_wheel_glide(false);
        rt.frame(0.);
        let event = watch(pending);
        rt.update(move |s, tx| {
            s.settings_reads.calls = Some(Vec::new());
            s.settings_reads.now = Some(Instant::now());
            s.settings_waiting.calls = Some(Vec::new());
            linked(s);
            take_watch(&mut s.data, event);
            take_registry(&mut s.data, Some(registry()));
            take_schema(&mut s.data, MODULE.into(), Ok(schema()));
            s.panes.settings.depth = Some(Depth::Expert);
            s.open_view_keyed(crate::views::SETTINGS_PLACE, tx);
            let window = views_mut(s, tx.window_key());
            window.page = Page::Module(MODULE.into());
            window.level = billing();
            let now = crate::gate::now(s);
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
        });
        let mut joint = Self {
            rt,
            a_open: true,
            b: None,
            seen: 0,
        };
        joint.draw();
        crate::gate::take_authorized();
        crate::gate::take_attempted();
        joint
    }

    /// Drafts that must never ride along with the module's under Billing:
    /// Everywhere's change of the top-level order, Website's change of a
    /// model's consumers and a change to the spending limits, each held
    /// before the person begins. Returns them as they stand.
    fn hold_beside(&mut self) -> Vec<Option<editing::Draft>> {
        self.update(|s, _| {
            for level in [Level::User, Level::Project(WEBSITE.into())] {
                let project = match &level {
                    Level::Project(id) => Some(id.as_str()),
                    _ => None,
                };
                let above = if project.is_some() {
                    "workspace"
                } else {
                    "fleet"
                };
                let shown = show(&level, Half::Shown, project, None);
                let upper = show(&level, Half::Above, project, Some(above));
                Driver::sample_shows(&mut s.data, &at(level.clone()), shown, upper);
            }
            let body = spending::scenes::schema();
            let tracker = decode_schema(&serde_json::to_vec(&body).unwrap()).unwrap();
            sample::install(s, sample::with_defaults(tracker.clone()));
            sample::install_at(
                s,
                &limits::key(),
                spending::scenes::limits_read(tracker, &json!({})),
            );
            for (key, path, value) in [
                (
                    at(Level::User),
                    GLOBAL_ORDER,
                    json!(["global-b", "global-a"]),
                ),
                (
                    at(Level::Project(WEBSITE.into())),
                    "/models/openai~1gpt~05/only_for",
                    json!(["chat", "review"]),
                ),
                (
                    limits::key(),
                    "/spend_limits/overall",
                    json!({"day_usd": 25}),
                ),
            ] {
                assert!(
                    s.data
                        .settings
                        .draft_forms(&key)
                        .unwrap_or_else(|| panic!("missing paired reads for {key:?}"))
                        .stage(path, EditAction::Set(value)),
                    "{key:?} holds its change"
                );
            }
        });
        self.draw();
        self.beside()
    }

    /// The drafts [`Self::hold_beside`] holds, as they stand now.
    fn beside(&self) -> Vec<Option<editing::Draft>> {
        let drafts = &self.rt.state.data.settings.drafts;
        [
            at(Level::User),
            at(Level::Project(WEBSITE.into())),
            limits::key(),
        ]
        .iter()
        .map(|key| drafts.get(key).cloned())
        .collect()
    }

    fn calls(&self) -> &[Request] {
        self.rt.state.settings_reads.calls.as_deref().unwrap()
    }

    /// Draws every open window a few frames, answering each settings read
    /// they ask for.
    fn draw(&mut self) {
        self.draw_order(false);
    }

    /// As [`Self::draw`], with B drawn before A when `b_first`.
    fn draw_order(&mut self, b_first: bool) {
        for _ in 0..3 {
            if b_first {
                self.frames_of_b();
            }
            if self.a_open {
                settle(&mut self.rt, 2);
            }
            if !b_first {
                self.frames_of_b();
            }
            self.answer();
        }
    }

    fn frames_of_b(&mut self) {
        if let Some(b) = self.b.clone() {
            self.rt.with_window(&b, |window| settle(window, 2));
        }
    }

    /// Answers each settings read, and each registry listing, asked for
    /// since the last answer, as the files above say.
    fn answer(&mut self) {
        let fresh = &self.calls()[self.seen..];
        let reads: Vec<Read> = fresh
            .iter()
            .filter_map(|call| match call {
                Request::Shows(read) => Some(read.clone()),
                _ => None,
            })
            .collect();
        let listed = fresh.contains(&Request::Registry);
        self.seen = self.calls().len();
        if reads.is_empty() && !listed {
            return;
        }
        self.update(move |s, _| {
            if listed {
                take_registry(&mut s.data, Some(registry()));
            }
            for read in &reads {
                let (shown, above) = (reply(read, Half::Shown), reply(read, Half::Above));
                take_shows(&mut s.data, read, Some(shown), Some(above));
            }
        });
    }

    /// Runs `act` as a handler of an open window: A's, or B's once A has
    /// closed.
    fn update<R>(&mut self, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        self.in_window(!self.a_open, act)
    }

    /// Runs `act` as a handler of A, or of B when `in_b`.
    fn in_window<R>(&mut self, in_b: bool, act: impl FnOnce(&mut App, &mut Tx) -> R) -> R {
        let mut out = None;
        self.on(in_b, |window| window.update(|s, tx| out = Some(act(s, tx))));
        out.expect("the handler ran")
    }

    /// Runs `act` on A's runtime, or on B's when `in_b`.
    fn on<R>(&mut self, in_b: bool, act: impl FnOnce(&mut Runtime<App>) -> R) -> R {
        if in_b {
            let b = self.b.clone().expect("B is open");
            self.rt.with_window(&b, act).expect("B is open")
        } else {
            act(&mut self.rt)
        }
    }

    /// The window `in_b` names, as a review's owner and for its draws.
    fn which(&self, in_b: bool) -> Option<&str> {
        if in_b {
            self.b.as_deref()
        } else {
            crate::state::FIRST
        }
    }

    /// Opens window B beside A as New Window does, with its gate settled.
    /// The gate reads the clock of the window that last drew, and each
    /// window's runtime keeps its own clock, so B's gate is settled by B's
    /// clock, after a frame of its own.
    fn open_b(&mut self) {
        self.rt.update(crate::windows::new_window);
        let keys = self.rt.shared_window_keys();
        assert_eq!(keys.len(), 1, "one window beside A");
        let b = keys[0].to_owned();
        self.rt.with_window(&b, |window| {
            settle(window, 1);
            window.update(|s, tx| {
                let now = crate::gate::now(s);
                *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
            });
        });
        self.b = Some(b);
        self.draw();
    }

    /// A, or B when `in_b`, picks `level` and goes to `page`, as its scope
    /// picker and a link do.
    fn go_to(&mut self, in_b: bool, level: Level, page: Page) {
        self.in_window(in_b, move |s, tx| {
            let pane = settings_pane(s, tx.window_key()).expect("the window shows Settings");
            select_level(s, pane, level, tx);
            go(s, pane, page, tx);
        });
        self.draw();
    }

    /// A press in A, or in B when `in_b`, holding `list` as the provider's
    /// order in `key`'s draft, through every check a drawn control's press
    /// meets.
    fn press_order(&mut self, in_b: bool, key: &DraftKey, list: Value) {
        let key = key.clone();
        self.in_window(in_b, move |s, tx| {
            stage(s, tx.window_key(), &key, ORDER, EditAction::Set(list));
        });
        self.draw();
    }

    /// Each change `key`'s draft holds, in the order of its paths.
    fn held(&self, key: &DraftKey) -> Vec<(String, EditAction)> {
        let mut held: Vec<(String, EditAction)> = self
            .rt
            .state
            .data
            .settings
            .drafts
            .get(key)
            .map(|draft| {
                draft
                    .held()
                    .iter()
                    .map(|edit| (edit.path.clone(), edit.action.clone()))
                    .collect()
            })
            .unwrap_or_default();
        held.sort_by(|a, b| a.0.cmp(&b.0));
        held
    }

    /// Presses the Review… A draws, or B when `in_b`, which opens that
    /// window's review dialog: exactly one `config.plan` request goes out,
    /// and nothing else that writes. Returns the review it is for and its
    /// edits as the request writes them, in the order of their paths.
    fn review(&mut self, in_b: bool) -> (PlanId, Value) {
        let before = self.calls().len();
        self.on(in_b, |window| enter(window, review::REVIEW));
        let sent: Vec<&Request> = self.calls()[before..]
            .iter()
            .filter(|&call| writes(call))
            .collect();
        let [Request::LevelPlan { id, edits, .. }] = sent.as_slice() else {
            panic!("Review sends one plan request and nothing else, not {sent:?}");
        };
        let planned = (id.clone(), by_path(serde_json::to_value(edits).unwrap()));
        self.draw();
        planned
    }

    /// Delivers `view` to the request `id`, as the typed `config.plan`
    /// call returns it.
    fn answer_plan(&mut self, id: &PlanId, view: &Value) {
        let typed = serde_json::from_value::<ConfigPlanView>(view.clone())
            .map_err(|error| CallError::NotSent(Box::new(error)));
        let answer = plan_answer(typed);
        let id = id.clone();
        self.update(move |s, _| take_level_plan(&mut s.data, &id, answer));
        self.draw();
    }

    /// The card of `key`'s review as A draws it, or B when `in_b`.
    fn card(&self, in_b: bool, key: &DraftKey) -> Option<Card> {
        let data = &self.rt.state.data;
        let owner = Driver::owner(&self.rt.state, self.which(in_b));
        Driver::level_review(data).card(&data.settings, Driver::level_reads(data), key, owner)
    }

    /// Presses Apply in A's review dialog, or in B's when `in_b`: one
    /// `config.apply` of exactly `digest` goes out, authorized once at
    /// that window's gate for that digest alone.
    fn apply(&mut self, in_b: bool, digest: &str) {
        let before = self.applies().len();
        self.on(in_b, |window| enter(window, APPLY));
        assert_eq!(
            self.applies()[before..],
            [digest.to_owned()],
            "one approval of that plan goes out"
        );
        assert_eq!(
            crate::gate::take_authorized(),
            [apply_of(digest)],
            "the gate let through that one approval"
        );
        crate::gate::take_attempted();
        self.draw();
    }

    /// Presses from A, or from B when `in_b`, on the review `id` with what
    /// its Apply authorizes: Apply and Back to editing. A window that
    /// doesn't own the review reaches no gate and sends nothing.
    fn press_on(&mut self, in_b: bool, id: &PlanId, operation: &Operation) {
        let (id, operation) = (id.clone(), operation.clone());
        self.in_window(in_b, move |s, tx| {
            Driver::approve_level(s, &id, APPLY, operation, tx);
            Driver::cancel_level(s, &id, tx);
        });
        self.draw();
        assert!(
            crate::gate::take_attempted().is_empty(),
            "no press reached a gate"
        );
    }

    /// Whether A's press of Discard, or B's when `in_b`, drops `key`'s
    /// draft.
    fn discard(&mut self, in_b: bool, key: &DraftKey) -> bool {
        let key = key.clone();
        let dropped = self.in_window(in_b, move |s, tx| {
            Driver::discard_draft(s, tx.window_key(), &key)
        });
        self.draw();
        dropped
    }

    /// Delivers `answer` to the approval sent last.
    fn applied(&mut self, answer: ApplyAnswer) {
        let id = self
            .calls()
            .iter()
            .rev()
            .find_map(|call| match call {
                Request::LevelApply { id, .. } => Some(id.clone()),
                _ => None,
            })
            .expect("an approval was sent");
        self.update(move |s, _| take_level_apply(&mut s.data, &id, answer));
        self.draw();
    }

    /// Whether the control `key` A draws, or B when `in_b`, can be pressed.
    fn enabled(&mut self, in_b: bool, key: &str) -> bool {
        let key = key.to_owned();
        self.on(in_b, move |window| {
            window.elements().into_iter().any(|element| {
                element.key.as_deref() == Some(key.as_str())
                    && !element.exiting
                    && element.focusable
            })
        })
    }

    fn locked(&self, key: &DraftKey) -> bool {
        Driver::level_review(&self.rt.state.data).locked(key)
    }

    fn unsent(&self) -> Option<PlanId> {
        Driver::level_review(&self.rt.state.data).unsent().cloned()
    }

    /// The digest of each `config.apply` sent.
    fn applies(&self) -> Vec<String> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::LevelApply { operation, .. } => Some(operation.target.clone()),
                _ => None,
            })
            .collect()
    }

    /// The digest of each `config.plan_discard` sent.
    fn discards(&self) -> Vec<String> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::Discard(digest) => Some(digest.clone()),
                _ => None,
            })
            .collect()
    }

    /// The edits of each `config.plan` request sent.
    fn plans(&self) -> Vec<Value> {
        self.calls()
            .iter()
            .filter_map(|call| match call {
                Request::LevelPlan { edits, .. } => Some(serde_json::to_value(edits).unwrap()),
                _ => None,
            })
            .collect()
    }
}

/// The window's own Settings views.
fn own(rt: &Runtime<App>) -> &Views {
    &rt.state.windows.first().panes.settings
}

/// The control of the setting at `path` in the Settings pane `rt` draws.
fn control(rt: &Runtime<App>, path: &str) -> String {
    let which = rt.window_key();
    let pane = settings_pane(&rt.state, which).expect("the window shows Settings");
    fields::control_key(pane, path)
}

/// Presses Return on the control of the setting at `path`.
#[track_caller]
fn enter_at(rt: &mut Runtime<App>, path: &str) {
    let key = control(rt, path);
    enter(rt, &key);
}

fn text(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
        .and_then(|e| e.text)
}

/// Whether the list at `list` shows exactly `items`, in order, within two
/// seconds.
fn lists(rt: &mut Runtime<App>, list: &str, items: &[&str]) -> bool {
    eventually(rt, |rt| {
        items.iter().enumerate().all(|(at, item)| {
            text(rt, &control(rt, &format!("{list}/{at}"))).as_deref() == Some(*item)
        }) && text(rt, &control(rt, &format!("{list}/{}", items.len()))).is_none()
    })
}

fn back(rt: &mut Runtime<App>) {
    rt.update(|s, tx| s.go(false, tx));
    settle(rt, 4);
}

/// Moves the item holding the keyboard up by one.
fn alt_up(rt: &mut Runtime<App>) {
    press(
        rt,
        Key::Up,
        Mods {
            alt: true,
            ..Mods::default()
        },
    );
}

/// Empties A's search box and types `words` into it, one key at a time.
fn search_for(rt: &mut Runtime<App>, words: &str) {
    let pane = pane_id(&rt.state);
    focus(rt, &search_key(pane));
    press(
        rt,
        Key::Command('a'),
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    for letter in words.chars() {
        push(rt, Key::Text(letter.to_string()));
    }
    wait_for(rt, |rt| {
        rect_of(
            rt,
            &crate::panes::settings::pages::list_key(pane_id(&rt.state), "search"),
        )
        .is_some()
    });
}

/// Moves the keyboard's pick down A's search matches to the module's
/// setting at `path`.
#[track_caller]
fn pick(rt: &mut Runtime<App>, path: &str) {
    focus(rt, &crate::holder::pane_key(pane_id(&rt.state)));
    for _ in 0..20 {
        if own(rt)
            .anchor
            .as_ref()
            .is_some_and(|anchor| anchor.module == MODULE && anchor.path == path)
        {
            return;
        }
        push(rt, Key::Down);
    }
    panic!("no match for {path} among the search's rows");
}

/// Both places an edit once landed in the wrong setting, walked as a
/// person walks them under the project Billing: the provider's own account
/// order and the four models' allowed consumers. Each list opens with its
/// own items, read from Everywhere. The order is changed and one model's
/// list loses an item; Back is taken; a search at the Simple depth reaches
/// a model's list the switch hides; the scope is switched to Everywhere,
/// which shows its own saved order, and back; and a second window opens on
/// the same draft, where Review asks for Billing's own layer, the exact
/// escaped paths and the lists as changed. Its review says where each value
/// comes from now and would come from. A fresh Apply there is authorized
/// once, for that plan's digest alone. Meanwhile A, on the same draft,
/// can't take, cancel, approve or discard it until the answer comes. Nothing
/// is given back, nothing writes the top-level order, and the drafts of
/// Everywhere, Website and the spending limits never change.
#[test]
fn both_wrong_target_lists_keep_their_address_from_the_edit_to_one_apply_in_another_window() {
    let mut j = Joint::new(None);
    let beside = j.hold_beside();
    let draft = at(billing());
    let pane = pane_id(&j.rt.state);

    // The provider's own order, reached by keyboard, reads its own list.
    enter_at(&mut j.rt, "/providers");
    enter_at(&mut j.rt, PROVIDER);
    enter_at(&mut j.rt, ORDER);
    assert_eq!(page(&j.rt), values(ORDER));
    assert!(
        lists(&mut j.rt, ORDER, &["work", "personal"]),
        "Billing reads the provider's own order"
    );
    assert!(!shows(&j.rt, "global-a"), "never the top-level order");
    let second = control(&j.rt, &format!("{ORDER}/1"));
    focus(&mut j.rt, &second);
    alt_up(&mut j.rt);
    let order = (ORDER.to_owned(), EditAction::Set(reordered()));
    assert_eq!(j.held(&draft), std::slice::from_ref(&order));
    back(&mut j.rt);
    assert_eq!(
        page(&j.rt),
        values("/providers"),
        "Back goes to the provider"
    );

    // Each of the four models opens its own consumers; Claude's loses one.
    j.in_window(false, |s, tx| go(s, pane, Page::Module(MODULE.into()), tx));
    enter_at(&mut j.rt, "/models");
    let trimmed = json!(["chat", "review", "plan"]);
    for (entry, consumers) in MODELS {
        let list = format!("{entry}/only_for");
        enter_at(&mut j.rt, entry);
        enter_at(&mut j.rt, &list);
        assert_eq!(page(&j.rt), values(&list));
        assert!(
            lists(&mut j.rt, &list, consumers),
            "{entry} opens its own consumers"
        );
        if list == CLAUDE {
            enter(&mut j.rt, &format!("settings-item-remove-{pane}-{list}/3"));
            assert!(lists(&mut j.rt, &list, &["chat", "review", "plan"]));
        }
        back(&mut j.rt);
        assert_eq!(page(&j.rt), values("/models"));
    }
    let edits = [
        (CLAUDE.to_owned(), EditAction::Set(trimmed.clone())),
        order.clone(),
    ];
    assert_eq!(j.held(&draft), edits);

    // At Simple the models are hidden; a search finds Llama's list, opens
    // it under Billing with the switch kept, and Back returns to it.
    j.in_window(false, |s, tx| {
        s.panes.settings.depth = Some(Depth::Simple);
        go(s, pane, Page::Module(MODULE.into()), tx);
    });
    j.draw();
    assert!(
        eventually(&mut j.rt, |rt| rect_of(rt, &control(rt, "/models"))
            .is_none()),
        "Simple hides the models"
    );
    search_for(&mut j.rt, "Allowed consumers");
    pick(&mut j.rt, LLAMA);
    push(&mut j.rt, Key::Enter);
    assert_eq!(page(&j.rt), values(LLAMA));
    assert_eq!(own(&j.rt).level, billing(), "the search keeps Billing");
    assert_eq!(j.rt.state.panes.settings.depth, Some(Depth::Simple));
    assert!(lists(&mut j.rt, LLAMA, &["prefrontal.sidekick", "chat"]));
    back(&mut j.rt);
    assert_eq!(own(&j.rt).search, "Allowed consumers");
    focus(&mut j.rt, &crate::holder::pane_key(pane));
    push(&mut j.rt, Key::Escape);
    assert!(own(&j.rt).search.is_empty());
    assert_eq!(page(&j.rt), Page::Module(MODULE.into()));
    assert_eq!(j.held(&draft), edits);

    // Everywhere shows its own saved order, and Back returns to Billing.
    j.in_window(false, |s, _| s.panes.settings.depth = Some(Depth::Expert));
    let scope = level_control(&j.rt);
    enter(&mut j.rt, &scope);
    wait_for(&mut j.rt, |rt| focused(rt, crate::ui::picker::FIELD));
    j.draw();
    for letter in "Everywhere".chars() {
        push(&mut j.rt, Key::Text(letter.to_string()));
    }
    push(&mut j.rt, Key::Enter);
    assert_eq!(own(&j.rt).level, Level::User);
    assert_eq!(
        key_for(&j.rt.state, crate::state::FIRST),
        Some(at(Level::User))
    );
    j.in_window(false, |s, tx| go(s, pane, values(ORDER), tx));
    j.draw();
    assert!(
        lists(&mut j.rt, ORDER, &["work", "personal"]),
        "Everywhere shows its own saved order"
    );
    back(&mut j.rt);
    back(&mut j.rt);
    j.draw();
    assert_eq!(own(&j.rt).level, billing(), "Back returns to Billing");
    assert_eq!(page(&j.rt), Page::Module(MODULE.into()));
    assert_eq!(j.held(&draft), edits);

    // A second window takes up the same draft and reviews it.
    j.open_b();
    j.go_to(true, billing(), values(ORDER));
    let b = j.b.clone().unwrap();
    assert_eq!(key_for(&j.rt.state, Some(b.as_str())), Some(draft.clone()));
    assert!(
        j.on(true, |window| lists(window, ORDER, &["personal", "work"])),
        "B shows the draft's order"
    );
    let (id, sent) = j.review(true);
    assert_eq!(id.key, draft);
    assert_eq!(id.owner, Driver::owner(&j.rt.state, Some(b.as_str())));
    assert_eq!(
        sent,
        json!([
            {"module_id": MODULE, "layer": "project", "project_id": BILLING, "path": CLAUDE,
                "set": ["chat", "review", "plan"]},
            {"module_id": MODULE, "layer": "project", "project_id": BILLING, "path": ORDER,
                "set": ["personal", "work"]}
        ]),
        "Billing's own layer, the exact paths and the lists as changed"
    );
    let plan = billing_plan(
        0x51,
        json!([
            row(
                Some(BILLING),
                ORDER,
                (json!(["work", "personal"]), "user"),
                (reordered(), "project")
            ),
            row(
                Some(BILLING),
                CLAUDE,
                (json!(["chat", "review", "plan", "code"]), "user"),
                (trimmed, "project")
            )
        ]),
    );
    j.answer_plan(&id, &plan);
    assert!(j.card(false, &draft).is_none(), "A never shows B's plan");
    let card = j.card(true, &draft).expect("B shows its plan");
    let change = |path: &str| {
        card.changes
            .iter()
            .find(|change| change.path == path)
            .unwrap_or_else(|| panic!("the review shows {path}"))
    };
    let shown = change(ORDER);
    assert_eq!(shown.saved.lines, ["1. work", "2. personal"]);
    assert_eq!(shown.draft.lines, ["1. personal", "2. work"]);
    assert_eq!(shown.saved.source.as_deref(), Some(words::FROM_EVERYWHERE));
    assert_eq!(shown.draft.source.as_deref(), Some(words::TAG_SET_HERE));
    let shown = change(CLAUDE);
    assert_eq!(
        shown.saved.lines,
        ["1. chat", "2. review", "3. plan", "4. code"]
    );
    assert_eq!(shown.draft.lines, ["1. chat", "2. review", "3. plan"]);
    let operation = card.approve.expect("B offers Apply").operation;
    assert_eq!(operation, apply_of(&digest(0x51)));

    // A goes to the same list: the draft stays locked there until the
    // answer comes.
    j.go_to(false, billing(), values(ORDER));
    j.apply(true, &digest(0x51));
    assert!(j.locked(&draft));
    assert!(!j.enabled(false, review::REVIEW));
    assert!(!j.enabled(false, review::DISCARD));
    j.press_on(false, &id, &operation);
    assert!(!j.discard(false, &draft), "A's Discard is refused");
    j.press_order(false, &draft, json!(["work", "personal"]));
    assert_eq!(j.held(&draft), edits, "A's edit is refused");
    assert!(j.discards().is_empty(), "nothing is given back");
    assert_eq!(j.applies(), [digest(0x51)]);

    j.applied(ApplyAnswer::Applied);
    assert!(!j.locked(&draft));
    assert!(j.held(&draft).is_empty(), "the applied draft is done");
    j.press_on(true, &id, &operation);
    assert_eq!(j.applies(), [digest(0x51)], "no second approval");
    // Reconciled, the list takes A's edit and Discard again.
    j.press_order(false, &draft, reordered());
    assert_eq!(j.held(&draft), [order]);
    assert!(j.discard(false, &draft));
    assert!(j.discards().is_empty());
    assert_eq!(j.plans().len(), 1);
    assert!(
        j.plans()
            .iter()
            .flat_map(|edits| edits.as_array().unwrap())
            .all(|edit| edit["path"] != GLOBAL_ORDER),
        "nothing asked to write the top-level order"
    );
    assert_eq!(
        j.beside(),
        beside,
        "Everywhere's, Website's and the limits' drafts stay"
    );
}

#[test]
fn closing_the_add_sign_in_dialog_preserves_the_other_windows_review_and_budget_draft() {
    let mut j = Joint::new(None);
    let beside = j.hold_beside();
    assert!(beside.iter().all(Option::is_some));
    j.open_b();
    j.go_to(true, billing(), values(ORDER));
    let draft = at(billing());
    j.press_order(true, &draft, reordered());
    let (id, _) = j.review(true);
    j.answer_plan(&id, &billing_plan(0x71, reorder_rows(Some(BILLING))));
    assert!(j.enabled(true, APPLY));
    j.in_window(false, |s, _| {
        let (_, show) = crate::panes::sign_ins::scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "add-provider-match")
            .unwrap();
        show(s);
    });
    j.draw_order(true);
    assert!(j.enabled(false, "sign-ins-add-cancel"));
    assert!(!j.enabled(false, APPLY));
    assert!(j.enabled(true, APPLY));
    j.on(false, |window| enter(window, "sign-ins-add-cancel"));
    j.draw();
    assert!(!j.enabled(false, "sign-ins-add-cancel"));
    assert_eq!(j.unsent(), Some(id));
    assert!(j.applies().is_empty() && j.discards().is_empty());
    assert_eq!(j.beside(), beside);
    j.apply(true, &digest(0x71));
    assert_eq!(j.beside(), beside);
    assert!(j.discards().is_empty());
}

/// B reviews and applies Billing's change of the provider's order while A
/// shows the same draft, or Everywhere's own draft, in either order of
/// drawing. Before B sends, A can't take, cancel or approve B's plan, says
/// why it can't review, and sends nothing; on another draft it still
/// edits. Once B's approval is out, the draft is locked in every window
/// that shows it, B's closing included, until the answer comes; then A
/// changes it again. No window gives back a plan, and nothing is sent
/// twice.
#[test]
fn a_sent_draft_stays_locked_in_every_window_and_no_other_window_gives_back_its_plan() {
    for b_first in [false, true] {
        for same in [true, false] {
            let case = format!("B drawn first: {b_first}; A on the same draft: {same}");
            let mut j = Joint::new(None);
            let draft = at(billing());
            let everywhere = at(Level::User);
            let a_level = if same { billing() } else { Level::User };
            j.go_to(false, a_level, values(ORDER));
            j.open_b();
            j.go_to(true, billing(), values(ORDER));
            if !same {
                j.press_order(false, &everywhere, reordered());
                assert_eq!(j.held(&everywhere).len(), 1, "{case}");
            }
            j.press_order(true, &draft, reordered());
            j.draw_order(b_first);
            let (id, _) = j.review(true);
            j.draw_order(b_first);
            let why = if same {
                words::REVIEWED_ELSEWHERE
            } else {
                words::REVIEW_ELSEWHERE_FIRST
            };
            assert!(shows(&j.rt, why), "{case}: A says why");
            assert!(!j.enabled(false, review::REVIEW), "{case}");
            assert_eq!(j.enabled(false, review::DISCARD), !same, "{case}");

            let plan = billing_plan(0x52, reorder_rows(Some(BILLING)));
            j.answer_plan(&id, &plan);
            j.draw_order(b_first);
            let operation = j
                .card(true, &draft)
                .and_then(|card| card.approve)
                .expect("B offers Apply")
                .operation;
            assert!(j.card(false, &draft).is_none(), "{case}");
            j.press_on(false, &id, &operation);
            assert_eq!(j.unsent(), Some(id.clone()), "{case}: B's review stands");
            assert!(j.discards().is_empty() && j.applies().is_empty(), "{case}");

            j.apply(true, &digest(0x52));
            j.draw_order(b_first);
            assert!(j.locked(&draft), "{case}");
            if !same {
                j.press_order(false, &everywhere, json!(["work", "personal", "spare"]));
                assert_eq!(
                    j.held(&everywhere),
                    [(
                        ORDER.to_owned(),
                        EditAction::Set(json!(["work", "personal", "spare"]))
                    )],
                    "{case}: A still edits its own draft"
                );
                let plans = j.plans().len();
                j.in_window(false, |s, tx| {
                    Driver::review_level(s, tx.window_key(), &everywhere);
                });
                assert_eq!(j.plans().len(), plans, "{case}: no second review begins");
                j.go_to(false, billing(), values(ORDER));
            }
            assert!(!j.enabled(false, review::REVIEW), "{case}");
            assert!(!j.enabled(false, review::DISCARD), "{case}");
            j.press_on(false, &id, &operation);
            assert!(!j.discard(false, &draft), "{case}");
            j.press_order(false, &draft, json!(["work", "personal"]));
            assert_eq!(
                j.held(&draft),
                [(ORDER.to_owned(), EditAction::Set(reordered()))],
                "{case}: A's edit waits"
            );

            let b = j.b.take().unwrap();
            assert!(j.rt.request_close_window(&b));
            j.draw();
            assert!(j.locked(&draft), "{case}: locked in A though B is gone");
            assert!(!j.enabled(false, review::REVIEW), "{case}");

            j.applied(ApplyAnswer::Applied);
            assert!(!j.locked(&draft), "{case}");
            assert!(j.held(&draft).is_empty(), "{case}");
            j.press_order(false, &draft, reordered());
            assert_eq!(
                j.held(&draft),
                [(ORDER.to_owned(), EditAction::Set(reordered()))],
                "{case}: A changes it again"
            );
            assert!(j.discards().is_empty(), "{case}: nothing is given back");
            assert_eq!(j.applies(), [digest(0x52)], "{case}");
            assert_eq!(j.plans().len(), 1, "{case}");
        }
    }
}

/// A trusted window that does nothing beside a window that only looks, on
/// the same draft and on another: the looking window's Review, Discard and
/// edits ask for nothing and change nothing, and neither window makes a
/// request only the person may cause. Once the trusted window closes, the
/// looking window's own level is still read, and still nothing only the
/// person may cause is asked for.
#[test]
fn a_trusted_idle_window_and_a_window_that_only_looks_make_no_protected_request() {
    let mut j = Joint::new(None);
    let draft = at(billing());
    j.go_to(false, billing(), values(ORDER));
    j.press_order(false, &draft, reordered());
    j.open_b();
    j.in_window(true, |s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only()
    });
    crate::gate::take_attempted();
    for level in [billing(), Level::User] {
        let shown = at(level.clone());
        j.go_to(true, level, values(ORDER));
        let drafts = (j.held(&draft), j.held(&shown));
        assert!(!j.enabled(true, review::REVIEW));
        j.in_window(true, |s, tx| {
            Driver::review_level(s, tx.window_key(), &shown)
        });
        assert!(!j.discard(true, &draft));
        assert!(!j.discard(true, &shown));
        j.press_order(true, &shown, json!(["work"]));
        j.draw_order(true);
        assert_eq!((j.held(&draft), j.held(&shown)), drafts);
    }
    assert!(
        !j.calls().iter().any(writes),
        "nothing was planned, applied or given back"
    );
    assert!(crate::gate::take_attempted().is_empty());

    j.rt.update(crate::placement::close_or_quit);
    j.a_open = false;
    j.draw();
    let before = j.calls().len();
    j.update(|s, _| take_watch(&mut s.data, watch(None)));
    j.draw();
    let read: Vec<&DraftKey> = j.calls()[before..]
        .iter()
        .filter_map(|call| match call {
            Request::Shows(read) => Some(read.key()),
            _ => None,
        })
        .collect();
    assert!(
        read.contains(&&at(Level::User)),
        "B's level is still read: {read:?}"
    );
    assert!(!j.calls().iter().any(writes));
}

/// Changes the provider's order in the draft at `level` from its own
/// list's page, presses Review and answers it with `plan`. Returns the
/// review and the draft as it stood.
fn reviewed(j: &mut Joint, level: Level, plan: &Value) -> (PlanId, Vec<(String, EditAction)>) {
    let key = at(level.clone());
    j.go_to(false, level, values(ORDER));
    j.press_order(false, &key, reordered());
    let held = j.held(&key);
    assert_eq!(held.len(), 1);
    let (id, _) = j.review(false);
    j.answer_plan(&id, plan);
    (id, held)
}

/// The order's plan under Billing, or under Everywhere, written as an edit
/// of exactly that layer's file of the module: the one each control below
/// differs from where it says.
fn approvable(level: &Level, n: u8) -> Value {
    match level {
        Level::User => everywhere_plan(n, reorder_rows(None)),
        _ => billing_plan(n, reorder_rows(Some(BILLING))),
    }
}

/// Plans whose rows are the edit but whose write is not the draft's: Website's
/// file in place of Billing's, a second project's file beside Billing's,
/// the person's own file beside Billing's, and, for Everywhere, another
/// module's file of the person's. Each is set aside unapproved: no Apply,
/// no `config.apply` even for a press made on an approvable card's button,
/// and no plan given back but its own, once. The draft stays. The same
/// edit with the approvable plan is applied once, at both scopes.
#[test]
fn a_plan_writing_another_target_or_layer_sends_no_apply_and_gives_back_only_itself() {
    for level in [billing(), Level::User] {
        let mut j = Joint::new(None);
        let plan = approvable(&level, 0x60);
        reviewed(&mut j, level.clone(), &plan);
        let operation = j
            .card(false, &at(level.clone()))
            .and_then(|card| card.approve)
            .expect("the approvable plan offers Apply")
            .operation;
        assert_eq!(operation, apply_of(&digest(0x60)));
        j.apply(false, &digest(0x60));
        assert!(j.discards().is_empty());
    }

    let mut website = billing_file();
    website["target"]["project_id"] = json!(WEBSITE);
    let controls = [
        ("Website's file in place of Billing's", billing(), {
            let mut plan = approvable(&billing(), 0x61);
            plan["plan"]["changeset"]["apply_plan"]["project_file_approvals"] =
                json!([website.clone()]);
            plan
        }),
        ("a second project's file beside Billing's", billing(), {
            let mut plan = approvable(&billing(), 0x62);
            plan["plan"]["changeset"]["apply_plan"]["project_file_approvals"] =
                json!([billing_file(), website.clone()]);
            plan
        }),
        ("the person's own file beside Billing's", billing(), {
            let mut plan = approvable(&billing(), 0x63);
            plan["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"] =
                json!([user_file()]);
            plan
        }),
        ("another module's own file of the person's", Level::User, {
            let mut plan = approvable(&Level::User, 0x64);
            plan["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] =
                json!(limits::MODULE);
            plan
        }),
    ];
    for (case, level, plan) in controls {
        let mut j = Joint::new(None);
        let key = at(level.clone());
        let (id, held) = reviewed(&mut j, level, &plan);
        let own = plan["digest"].as_str().unwrap().to_owned();
        assert!(
            j.card(false, &key).and_then(|card| card.approve).is_none(),
            "{case}: no Apply"
        );
        j.press_on(false, &id, &apply_of(&own));
        assert!(j.applies().is_empty(), "{case}");
        assert_eq!(
            Driver::level_review(&j.rt.state.data).set_aside(&key),
            Some(words::PLAN_MISMATCH),
            "{case}"
        );
        assert_eq!(j.discards(), [own], "{case}: only its own plan goes back");
        assert_eq!(j.held(&key), held, "{case}: the draft stays");
    }
}

/// A plan that adopts Billing's and Studio's files as they stand, a change
/// already made in the files and waiting, comes back for Billing's edit
/// with rows that look like the edit. Whether or not the settings watch
/// names it as waiting, it is never this editor's: no Apply, no
/// `config.apply` and nothing given back, and the draft stays.
#[test]
fn a_waiting_file_adoption_is_never_applied_or_given_back_from_the_editor() {
    let adoption = synthetic(pinned!("project-plan-capture.json"), 0x70, |view| {
        view["skipped"] = json!([]);
        let changeset = &mut view["plan"]["changeset"];
        changeset["fields"] = reorder_rows(Some(BILLING));
        changeset["affected_projects"] = json!([BILLING]);
        let files = &mut changeset["apply_plan"]["project_file_approvals"];
        files[0]["target"]["module"] = json!(MODULE);
        files[0]["target"]["project_id"] = json!(BILLING);
        files[1]["target"]["module"] = json!(MODULE);
        files[1]["target"]["workspace_id"] = json!(STUDIO);
        changeset["apply_plan"]["tuple_targets"] = json!([{"module": MODULE, "project": BILLING}]);
    });
    let named = digest(0x70);
    for waiting in [true, false] {
        let mut j = Joint::new(waiting.then_some(named.as_str()));
        let key = at(billing());
        let (id, held) = reviewed(&mut j, billing(), &adoption);
        assert!(j.card(false, &key).and_then(|card| card.approve).is_none());
        j.press_on(false, &id, &apply_of(&named));
        let why = if waiting {
            words::PLAN_UNVERIFIED
        } else {
            words::PLAN_MISMATCH
        };
        assert_eq!(
            Driver::level_review(&j.rt.state.data).set_aside(&key),
            Some(why)
        );
        assert!(j.applies().is_empty());
        assert!(j.discards().is_empty(), "the adoption stays waiting");
        assert_eq!(j.held(&key), held);
    }
}
