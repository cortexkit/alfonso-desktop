//! Save program without a window or a daemon: one opening of the dialog, the
//! gate, and a count of everything sent. Replies are recorded or made in the
//! shape of recorded ones.

use std::time::Instant;

use serde_json::{Value, json};
use subc_control::config::ConfigStatus;
use subc_protocol::ErrorBody;

use super::super::Reading;
use super::super::advanced::Limits;
use super::super::entry::EnvValue;
use super::super::form::NAMES_UNCHECKED;
use super::super::variables::{
    STOP_ALREADY, STOP_MAYBE, STOP_NOT_USED, STOP_NOTHING, Secrets, vault_id,
};
use super::*;
use crate::gate::{Gate, Press};
use crate::panes::connections::tools::shared::Shared;
use crate::wire::connections::decode_overview;
use crate::wire::mcp_adapter::{Access, decode_list};
use crate::wire::settings::{decode_plan, decode_show, plan_request};

const NOTES: &str = "/home/ada/Notes";
const SLUG: &str = "notes-index";
const GENERATION: u64 = 12;
const DIGEST: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
const INCARNATIONS: [&str; 2] = [
    "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
];
/// The start of every secret typed in these tests.
const SENTINEL: &str = "sentinel-key-5d2a";

/* --------------------------------------------------------------- bodies */

fn show_with(generation: u64, effective: Value, own: Value, sources: Value) -> Show {
    decode_show(
        &serde_json::to_vec(&json!({
            "base_generation": generation,
            "effective": { "servers": effective },
            "layers": [
                { "document": { "servers": {} }, "layer": "default" },
                { "document": { "servers": own }, "layer": "user" },
            ],
            "module_id": MODULE_ID,
            "op": "config.show",
            "sources": sources,
            "stamped": true,
        }))
        .unwrap(),
    )
    .unwrap()
}

/// Settings with no server.
fn empty(generation: u64) -> Show {
    show_with(
        generation,
        json!({}),
        json!({}),
        json!({ "/servers": "default" }),
    )
}

/// The defaults the adapter's recorded schema gives an entry's members.
fn schema_defaults() -> Map<String, Value> {
    let schema: Value = serde_json::from_slice(fixture_bytes!(
        "config-settings-v1/schema-mcp-access.reply.json"
    ))
    .unwrap();
    let entry = &schema["schema"]["properties"]["servers"]["patternProperties"];
    let (_, entry) = entry.as_object().unwrap().iter().next().unwrap();
    entry["properties"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(name, member)| Some((name.clone(), member.get("default")?.clone())))
        .collect()
}

/// `entry` as the settings in effect hold it, beside its members' defaults.
fn in_effect(entry: &Value) -> Value {
    let mut held = schema_defaults();
    held.extend(entry.as_object().unwrap().clone());
    Value::Object(held)
}

/// The settings after `entry` was saved as `slug`.
fn holding(slug: &str, entry: &Value) -> Show {
    let effective = in_effect(entry);
    let sources: Map<String, Value> = effective
        .as_object()
        .unwrap()
        .keys()
        .map(|member| {
            let set = entry.get(member).is_some();
            let source = if set { "user" } else { "default" };
            (format!("/servers/{slug}/{member}"), json!(source))
        })
        .collect();
    show_with(
        GENERATION + 1,
        json!({ slug: effective }),
        json!({ slug: entry }),
        Value::Object(sources),
    )
}

/// The record a plan shows in place of the vault reference `id`.
fn hidden(id: &str) -> Value {
    let canonical =
        format!(r#"{{"domain":"subc-config/value","value":{{"vault_ref":"{id}"}},"version":1}}"#);
    let digest = format!("sha256:{:x}", Sha256::digest(canonical));
    json!({ "kind": "redacted", "digest": digest, "redacted": true })
}

/// `value` with every vault reference in it hidden.
fn recorded(value: &Value) -> Value {
    match value.as_object() {
        Some(object) if object.contains_key("vault_ref") => {
            hidden(object["vault_ref"].as_str().unwrap())
        }
        Some(object) => object
            .iter()
            .map(|(name, value)| (name.clone(), recorded(value)))
            .collect(),
        None => value.clone(),
    }
}

fn plan_row(path: &str, new: Value, source: &str) -> Value {
    let new = if new.get("kind") == Some(&json!("redacted")) {
        new
    } else {
        json!({ "kind": "value", "value": new })
    };
    json!({
        "apply": "live", "module_id": MODULE_ID, "new": new, "new_source": source,
        "old": { "kind": "value", "value": null }, "old_source": "default",
        "path": path, "project_id": null, "reasons": [],
    })
}

/// The rows Subconscious lists for the new server `slug`: one for each
/// single value of the entry, one for each default it leaves out, and for
/// the first server on a computer one for the whole list.
fn plan_rows(slug: &str, entry: &Value, first: bool) -> Vec<Value> {
    fn values(path: String, value: &Value, rows: &mut Vec<Value>) {
        match value.as_object() {
            Some(object) if !object.is_empty() && !object.contains_key("vault_ref") => {
                for (name, value) in object {
                    values(format!("{path}/{name}"), value, rows);
                }
            }
            _ => rows.push(plan_row(&path, recorded(value), "user")),
        }
    }
    let at = format!("/servers/{slug}");
    let mut rows = Vec::new();
    if first {
        let mut row = plan_row(
            "/servers",
            json!({ slug: recorded(&in_effect(entry)) }),
            "default",
        );
        row["old"] = json!({ "kind": "value", "value": {} });
        rows.push(row);
    }
    values(at.clone(), entry, &mut rows);
    for (name, value) in schema_defaults() {
        if entry.get(&name).is_none() {
            rows.push(plan_row(&format!("{at}/{name}"), value, "default"));
        }
    }
    rows
}

/// A recorded edit plan's view, with the rows given, for the adapter.
fn view(rows: &[Value]) -> Value {
    let sample: Value =
        serde_json::from_slice(fixture_bytes!("config-settings-v1/pending-edit-plan.json"))
            .unwrap();
    let mut view = sample["reply"]["view"].clone();
    view["digest"] = json!(DIGEST);
    let changes = &mut view["plan"]["changeset"];
    changes["fields"] = json!(rows);
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(MODULE_ID);
    view
}

fn plan_of(view: &Value) -> PlanView {
    decode_plan(&serde_json::to_vec(&json!({ "op": "config.plan", "view": view })).unwrap())
        .unwrap()
}

fn plan(rows: &[Value]) -> PlanView {
    plan_of(&view(rows))
}

fn refusal(code: &str) -> CallError {
    CallError::Module(ErrorBody::new(code, "words this app never shows"))
}

fn lost() -> CallError {
    CallError::OutcomeUnknown(Box::new(std::io::Error::other("lost")))
}

fn created(id: &str, incarnation: &str) -> Result<Vec<u8>, CallError> {
    Ok(serde_json::to_vec(&json!({ "result": { "id": id, "incarnation": incarnation } })).unwrap())
}

fn status(state: &str) -> ConfigStatus {
    let sample: Value = serde_json::from_slice(fixture_bytes!(
        "config-settings-v1/project-status-root-io.json"
    ))
    .unwrap();
    let mut status = sample["reply"]["status"].clone();
    status["state"] = json!(state);
    serde_json::from_value(status).unwrap()
}

fn vault_list(keys: &[(&str, &str)]) -> Vec<u8> {
    let rows: Vec<Value> = keys
        .iter()
        .map(|(id, incarnation)| {
            json!({
                "groups": [], "id": id, "incarnation": incarnation, "kind": "api_key",
                "name": id, "permissions": [], "setup": [], "status": { "state": "ok" },
            })
        })
        .collect();
    serde_json::to_vec(&json!({ "result": { "rows": rows } })).unwrap()
}

/* ---------------------------------------------------------------- world */

/// Everything sent, by kind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Calls {
    creates: usize,
    plans: usize,
    applies: usize,
    discards: usize,
    shows: usize,
    plan_gets: usize,
}

fn calls(creates: usize, plans: usize, applies: usize, discards: usize) -> Calls {
    Calls {
        creates,
        plans,
        applies,
        discards,
        ..Calls::default()
    }
}

/// One opening of the dialog, with the window's protected fields, and the
/// runtime's presses.
struct World {
    opening: u64,
    form: Form,
    variables: Variables,
    saving: Saving,
    saves: Saves,
    link: Option<u64>,
    fields: BTreeMap<RowId, String>,
    calls: Calls,
    /// Every create's body, in order.
    creates: Vec<Vec<u8>>,
    /// Every settings call, in order.
    settings: Vec<Request>,
    /// The reads out after a lost apply, by number.
    reads: Vec<u64>,
    operations: Vec<Operation>,
    /// The reads the last report left to be sent.
    left: Reads,
    printed: String,
}

impl World {
    /// A filled-in form on a computer that offers every sandbox and asks
    /// before settings change, with `Notes index` running `notes-index`.
    fn new() -> Self {
        let mut form = Form::default();
        let asked = form.ask_settings();
        form.settings_answered(asked, Some(&empty(GENERATION)));
        let sent = Shared::default().overview_sent();
        form.overview_sent(sent);
        let overview =
            decode_overview(fixture_bytes!("connections-local-mcp-v1.2/overview.json")).unwrap();
        form.overview_answered(sent, Some(&overview));
        let asked = form.ask_choices();
        let list = decode_list(fixture_bytes!("connectors-local-mcp-v1/list.json")).unwrap();
        form.choices_answered(asked, Some(&list));
        form.edit_name("Notes index");
        form.edit_program("notes-index");
        let mut variables = Variables::default();
        let asked = variables.ask_status();
        variables.status_answered(asked, Some(&status("stamped")));
        Self {
            opening: 1,
            form,
            variables,
            saving: Saving::default(),
            saves: Saves::default(),
            link: Some(1),
            fields: BTreeMap::new(),
            calls: Calls::default(),
            creates: Vec::new(),
            settings: Vec::new(),
            reads: Vec::new(),
            operations: Vec::new(),
            left: Reads::default(),
            printed: String::new(),
        }
    }

    /// The same with two secrets, `TOKEN` and `API_KEY`, and `REGION` in
    /// between, which isn't one.
    fn mixed() -> Self {
        let mut world = Self::new();
        world.secret("TOKEN");
        world.plain("REGION", "eu");
        world.secret("API_KEY");
        world
    }

    fn secret(&mut self, name: &str) -> RowId {
        let id = self.variables.add();
        self.variables.edit_name(id, name);
        self.type_key(id, &format!("{SENTINEL}-{name}"));
        id
    }

    fn type_key(&mut self, id: RowId, text: &str) {
        assert!(self.variables.key_edited(id, text));
        self.fields.insert(id, text.to_owned());
    }

    fn plain(&mut self, name: &str, value: &str) -> RowId {
        let id = self.variables.add();
        self.variables.edit_name(id, name);
        self.variables.set_secret(id, false);
        self.variables.edit_value(id, value);
        id
    }

    fn row(&self, name: &str) -> RowId {
        let mut rows = self.variables.rows().iter();
        rows.find(|row| row.name() == name).unwrap().id()
    }

    fn shown(&self) -> Option<Approval> {
        Saving::shows(self.opening, &self.form, &self.variables, self.link).ok()
    }

    fn approval(&self) -> Result<Approval, Blocked> {
        self.saving.approval(
            self.opening,
            &self.saves,
            &self.form,
            &self.variables,
            self.link,
        )
    }

    /// A press on Save program, as the window makes it.
    fn press(&mut self) -> u64 {
        let approval = self.approval().expect("Save program can be pressed");
        let now = Instant::now();
        Gate::settled(now)
            .press(&approval.operation, Press::Direct, now)
            .unwrap();
        self.operations.push(approval.operation.clone());
        let keys = approval
            .reviewed
            .new_keys()
            .map(|row| (row, KeyText::new(self.fields[&row].clone())))
            .collect();
        let (attempt, step) = self.saves.start(&approval, keys).unwrap();
        self.saving.pressed(attempt, &mut self.variables);
        self.run(vec![step]);
        attempt
    }

    /// Counts and keeps what the runtime sends, and hands the reports over.
    fn run(&mut self, steps: Vec<Step>) {
        for step in steps {
            self.printed += &format!("{step:?} {:?}", self.saves);
            match step {
                Step::Create { request, .. } => {
                    self.calls.creates += 1;
                    self.creates.push(request.2.as_ref().to_vec());
                }
                Step::Settings(request) => {
                    match &request {
                        Request::UndoPlan { .. } => self.calls.plans += 1,
                        Request::Apply { digest, .. } => {
                            assert_eq!(digest, DIGEST);
                            self.calls.applies += 1;
                        }
                        Request::Discard(digest) => {
                            assert_eq!(digest, DIGEST);
                            self.calls.discards += 1;
                        }
                        Request::Shows { serial, modules } => {
                            assert_eq!(modules, &[MODULE_ID]);
                            self.calls.shows += 1;
                            self.reads.push(*serial);
                        }
                        other => panic!("not one of this press's calls: {other:?}"),
                    }
                    self.settings.push(request);
                }
                Step::PlanStands { serial, digest } => {
                    assert_eq!(digest, DIGEST);
                    self.calls.plan_gets += 1;
                    self.reads.push(serial);
                }
                Step::Report(report) => {
                    if report.opening == self.opening {
                        self.left =
                            self.saving
                                .report(&report, &mut self.form, &mut self.variables);
                    }
                }
            }
        }
        self.printed += &format!("{:?} {:?}", self.saving, self.variables);
    }

    fn create_answers(&mut self, attempt: u64, reply: Result<Vec<u8>, CallError>) {
        let shown = self.shown();
        let steps = self.saves.created(
            attempt,
            reply.as_ref().map(Vec::as_slice),
            Some(&[]),
            shown.as_ref(),
        );
        self.run(steps);
    }

    /// The vault keeps the variable `name`'s key.
    fn keeps(&mut self, attempt: u64, name: &str, incarnation: &str) {
        self.create_answers(attempt, created(&id_of(name), incarnation));
    }

    fn plan_answers(&mut self, attempt: u64, answer: Planned) {
        let shown = self.shown();
        let steps = self.saves.planned(attempt, answer, shown.as_ref());
        self.run(steps);
    }

    fn apply_answers(&mut self, attempt: u64, answer: Answer) {
        let steps = self.saves.applied(attempt, DIGEST, answer);
        self.run(steps);
    }

    fn settings_show(&mut self, shows: Result<Show, String>) {
        let serial = self.reads.pop().expect("a read is out");
        let shows = shows.map(|show| BTreeMap::from([(MODULE_ID.to_owned(), show)]));
        let steps = self.saves.shown(serial, &shows);
        self.run(steps);
    }

    fn plan_read(&mut self, stands: Option<bool>) {
        let serial = self.reads.pop().expect("a read is out");
        let steps = self.saves.plan_read(serial, stands);
        self.run(steps);
    }

    /// The link changes to `link`, or goes: the runtime and the opening are
    /// told before anything is read on it.
    fn link(&mut self, link: Option<u64>) {
        self.link = link;
        self.form.link_changed();
        self.variables.link_changed();
        let steps = self.saves.link_changed(link.is_some());
        self.run(steps);
    }

    fn close(&mut self) {
        self.saves.closed(self.opening);
        self.opening += 1;
    }

    /// The vault's list read a report left to be sent.
    fn vault_answers(&mut self, keys: &[(&str, &str)]) {
        let asked = self.left.vault.take().expect("the vault's list is read");
        self.variables.vault_answered(asked, Ok(&vault_list(keys)));
    }

    /// The entry the one plan sent sets, whole.
    fn planned_entry(&self) -> Value {
        let mut plans = self.settings.iter().filter_map(|request| match request {
            Request::UndoPlan { edits, .. } => Some(edits),
            _ => None,
        });
        let edits = plans.next_back().expect("a plan");
        match edits.as_slice() {
            [edit] => match &edit.action {
                crate::wire::settings::EditAction::Set(entry) => entry.clone(),
                other => panic!("{other:?}"),
            },
            edits => panic!("one edit, not {}", edits.len()),
        }
    }

    /// The exact plan of the entry asked for.
    fn exact(&self) -> Planned {
        Planned::Plans(vec![plan(&plan_rows(SLUG, &self.planned_entry(), false))])
    }

    /// Presses and lets every new key be kept and the plan come back, so the
    /// apply is out.
    fn applying(&mut self) -> u64 {
        let attempt = self.planning();
        let exact = self.exact();
        self.plan_answers(attempt, exact);
        assert_eq!(self.calls.applies, 1);
        attempt
    }

    /// Presses and lets every new key be kept, so the plan is out.
    fn planning(&mut self) -> u64 {
        let attempt = self.press();
        let names: Vec<String> = self
            .variables
            .rows()
            .iter()
            .filter(|row| row.secret())
            .map(|row| row.name().to_owned())
            .collect();
        for (name, incarnation) in names.iter().zip(INCARNATIONS) {
            self.keeps(attempt, name, incarnation);
        }
        assert_eq!(self.calls.plans, 1);
        attempt
    }

    /// What each secret's row says of its key.
    fn said(&self, name: &str) -> Option<&'static str> {
        self.variables.said(self.row(name))
    }

    fn why(&self) -> &Why {
        self.saving.said().expect("the press stopped")
    }
}

fn id_of(name: &str) -> String {
    format!("apikey:mcp-env-{SLUG}:{name}")
}

fn kept_reference(name: &str) -> Value {
    json!({ "credential_ref": { "vault_ref": id_of(name) } })
}

/* ---------------------------------------------------------------- press */

/// One press plans exactly the entry, against the settings the form read,
/// and applies that plan. Whole entries, for a plain, a secret and a mixed
/// set of variables.
#[test]
fn one_press_keeps_each_new_key_and_makes_and_applies_one_plan() {
    let entry = |env: Option<Value>| {
        let mut entry = json!({ "command": "notes-index", "access": "folders_internet" });
        if let Some(env) = env {
            entry["env"] = env;
        }
        entry
    };
    type Fill = fn(&mut World);
    let sets: [(Fill, usize, Value); 4] = [
        (|_| {}, 0, entry(None)),
        (
            |world| {
                world.plain("REGION", "eu");
            },
            0,
            entry(Some(json!({ "REGION": { "value": "eu" } }))),
        ),
        (
            |world| {
                world.secret("TOKEN");
            },
            1,
            entry(Some(json!({ "TOKEN": kept_reference("TOKEN") }))),
        ),
        (
            |world| {
                world.secret("TOKEN");
                world.plain("REGION", "eu");
                world.secret("API_KEY");
            },
            2,
            entry(Some(json!({
                "TOKEN": kept_reference("TOKEN"),
                "REGION": { "value": "eu" },
                "API_KEY": kept_reference("API_KEY"),
            }))),
        ),
    ];
    for (fill, creates, expected) in sets {
        let mut world = World::new();
        fill(&mut world);
        let attempt = world.applying();
        assert_eq!(world.planned_entry(), expected);
        let Request::UndoPlan { bases, edits, .. } = &world.settings[0] else {
            panic!("the plan goes first");
        };
        assert_eq!(
            plan_request(edits, bases.clone()),
            json!({
                "op": "config.plan",
                "base_generations": { MODULE_ID: GENERATION },
                "edits": [{
                    "module_id": MODULE_ID, "layer": "user",
                    "path": "/servers/notes-index", "set": expected,
                }],
            })
        );
        assert_eq!(world.saving.program(), None);
        world.apply_answers(attempt, Answer::Applied(GENERATION + 1));
        assert_eq!(world.calls, calls(creates, 1, 1, 0));
        let program = world.saving.program().expect("saved");
        assert_eq!(
            (program.name.as_str(), program.slug.as_str()),
            ("Notes index", SLUG)
        );
        assert_eq!(program.entry.value(), expected);
        assert!(!world.saves.held(SLUG));
        assert_eq!(world.approval(), Err(Blocked::Saved), "never a second time");
    }
}

/// The creates go one after the other, in row order, each only after the one
/// before was kept, and the plan only after them all.
#[test]
fn new_keys_are_kept_in_row_order_before_the_plan() {
    let mut world = World::mixed();
    let attempt = world.press();
    assert_eq!(world.saves.progress(attempt), Some(Progress::KeepingKeys));
    assert_eq!(world.calls, calls(1, 0, 0, 0));
    world.keeps(attempt, "TOKEN", INCARNATIONS[0]);
    assert_eq!(world.calls, calls(2, 0, 0, 0));
    world.keeps(attempt, "API_KEY", INCARNATIONS[1]);
    assert_eq!(world.calls, calls(2, 1, 0, 0));
    assert_eq!(world.saves.progress(attempt), Some(Progress::Planning));
    let sent: Vec<Value> = world
        .creates
        .iter()
        .map(|body| serde_json::from_slice(body).unwrap())
        .collect();
    let create = |name: &str| {
        json!({ "method": "apikey.create", "params": {
            "name": format!("mcp-env-{SLUG}:{name}"), "key": format!("{SENTINEL}-{name}"),
        } })
    };
    assert_eq!(sent, [create("TOKEN"), create("API_KEY")]);
}

/// The operation holds the module, the slug, the settings' generation and
/// the entry, every text with its length before it, and never a key.
#[test]
fn the_press_names_exactly_what_it_writes() {
    let mut world = World::new();
    world.form.add_arg();
    world.form.edit_arg(0, "--local");
    world.form.edit_working_folder("/home/ada/Notes/a");
    let mut sandbox = world.form.sandbox().clone();
    sandbox.add_folder(NOTES);
    world.form.set_sandbox(sandbox);
    let region = world.plain("REGION", "eu");
    let operation = world.approval().unwrap().operation;
    assert_eq!(operation.kind, "config.plan+config.apply");
    assert_eq!(operation.target, "17:mcp-stdio-adapter11:notes-index");
    assert_eq!(
        operation.choice,
        "2:127:command11:notes-index4:args1:17:--local3:env1:16:REGION5:value2:eu\
         6:access16:folders_internet7:folders1:115:/home/ada/Notes3:cwd1:117:/home/ada/Notes/a"
    );

    let token = world.secret("TOKEN");
    let reviewed = world.approval().unwrap().reviewed;
    let operation = world.approval().unwrap().operation;
    assert_eq!(operation.kind, "apikey.create+config.plan+config.apply");
    let revision = reviewed.variables[1].revision.to_string();
    let named = format!(
        "5:TOKEN7:new key25:mcp-env-notes-index:TOKEN{}:{revision}",
        revision.len()
    );
    assert!(operation.choice.contains(&named), "{}", operation.choice);
    assert!(!operation.choice.contains(SENTINEL));

    // Every change makes another operation.
    let mut seen = vec![operation];
    let mut changed = |world: &World, what: &str| {
        let operation = world.approval().unwrap().operation;
        assert!(!seen.contains(&operation), "{what}");
        seen.push(operation);
    };
    world.type_key(token, "sentinel-key-5d2a-other");
    changed(&world, "another key");
    world.variables.edit_value(region, "us");
    changed(&world, "another value");
    world.variables.edit_name(region, "ZONE");
    changed(&world, "another variable");
    world.variables.remove(region);
    changed(&world, "one variable less");
    world.plain("ZONE", "us");
    changed(&world, "another order");
    world.form.edit_arg(0, "--locale");
    changed(&world, "another argument");
    world.form.add_arg();
    changed(&world, "one more argument, though empty");
    world.form.edit_name("Notes");
    changed(&world, "another slug");
    let asked = world.form.ask_settings();
    world
        .form
        .settings_answered(asked, Some(&empty(GENERATION + 1)));
    changed(&world, "newer settings");
}

/// The gate's press lets one start through; a second press waits for the
/// first, in this opening and in any other.
#[test]
fn a_slug_has_one_press_at_a_time() {
    let mut world = World::new();
    let attempt = world.press();
    assert_eq!(world.approval(), Err(Blocked::Pending));
    let mut other = World::new();
    other.opening = 7;
    let approval = other
        .saving
        .approval(7, &world.saves, &other.form, &other.variables, Some(1));
    assert_eq!(approval, Err(Blocked::Held));
    assert_eq!(
        Blocked::Held.words(),
        Some("A program with this name is being saved. Save program waits.")
    );
    assert_eq!(
        Blocked::LevelChanging.words(),
        Some("The safety level is being changed. Save program waits.")
    );
    let approval = other.approval().unwrap();
    assert!(matches!(
        world.saves.start(&approval, Vec::new()),
        Err(Refused::Busy)
    ));
    world.plan_answers(attempt, Planned::Failed("no".into()));
    assert!(!world.saves.held(SLUG));

    // Keys that aren't exactly the ones named start nothing.
    let mut world = World::mixed();
    let approval = world.approval().unwrap();
    let rows: Vec<RowId> = approval.reviewed.new_keys().collect();
    let key = |text: &str| KeyText::new(text.to_owned());
    for keys in [
        vec![],
        vec![(rows[0], key("a"))],
        vec![(rows[1], key("a")), (rows[0], key("b"))],
        vec![(rows[0], key("a")), (rows[1], key(" "))],
    ] {
        assert!(matches!(
            world.saves.start(&approval, keys),
            Err(Refused::Keys)
        ));
    }
    assert!(!world.saves.held(SLUG));
    world.link = None;
    assert_eq!(world.approval(), Err(Blocked::NoLink));
}

/// Settings' Safety level page waits while a write is out, also after the
/// opening that pressed closed, and no longer once only reads are left.
#[test]
fn a_press_is_busy_while_a_write_may_go_or_is_out() {
    let mut world = World::mixed();
    assert!(!world.saves.busy());
    let attempt = world.press();
    assert!(world.saves.busy(), "a key is being kept");
    world.saves.closed(world.opening);
    assert!(world.saves.busy(), "it is still out");
    world.keeps(attempt, "TOKEN", INCARNATIONS[0]);
    assert!(!world.saves.busy());

    let mut world = World::new();
    let attempt = world.applying();
    assert!(world.saves.busy());
    world.apply_answers(attempt, Answer::Lost);
    assert!(!world.saves.busy(), "the settings are read, not written");
}

/// Every part of the program's line can be told from the next.
#[test]
fn the_review_quotes_what_holds_a_space_or_nothing() {
    let args = |args: &[&str]| args.iter().map(|arg| (*arg).to_owned()).collect::<Vec<_>>();
    for (program, args, line) in [
        ("notes-index", args(&["--local"]), "notes-index --local"),
        ("notes-index", args(&[]), "notes-index"),
        (
            "/opt/my tools/x",
            args(&["a b", "", "c"]),
            "\u{201c}/opt/my tools/x\u{201d} \u{201c}a b\u{201d} \u{201c}\u{201d} c",
        ),
    ] {
        assert_eq!(program_line(program, &args), line);
    }
}

/* ----------------------------------------------------------------- keys */

/// A receipt fills the place of its own create alone: with the two answers
/// swapped, no plan goes.
#[test]
fn swapped_receipts_never_reach_a_plan() {
    let mut world = World::mixed();
    let attempt = world.press();
    world.keeps(attempt, "API_KEY", INCARNATIONS[1]);
    assert_eq!(world.calls, calls(1, 0, 0, 0));
    assert_eq!(world.why(), &Why::Key);
    assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED));
    assert_eq!(world.said("API_KEY"), Some(STOP_NOTHING));
    assert_eq!(world.said("REGION"), None);
}

/// A create that fails, or whose answer is lost, stops the press before the
/// plan, and each row says what became of its key.
#[test]
fn a_create_that_fails_or_is_lost_stops_before_the_plan() {
    let exists = || {
        let sample: Value =
            serde_json::from_slice(fixture_bytes!("mcp-remote-key-v1/mcp-remote-key.json"))
                .unwrap();
        Ok(serde_json::to_vec(&sample["apikey.create"]["exists"]["body"]).unwrap())
    };
    type Reply = Result<Vec<u8>, CallError>;
    let answers: [(&str, Reply, &str); 5] = [
        ("lost", Err(lost()), STOP_MAYBE),
        ("unreadable", Ok(b"no".to_vec()), STOP_MAYBE),
        ("refused", Err(refusal("nope")), STOP_NOTHING),
        ("exists", exists(), STOP_ALREADY),
        (
            "no incarnation",
            created(&id_of("API_KEY"), ""),
            STOP_NOT_USED,
        ),
    ];
    for (case, second, words) in answers {
        let mut world = World::mixed();
        let attempt = world.press();
        world.keeps(attempt, "TOKEN", INCARNATIONS[0]);
        world.create_answers(attempt, second);
        assert_eq!(world.calls, calls(2, 0, 0, 0), "{case}");
        assert_eq!(world.why().words(), "The program wasn\u{2019}t saved.");
        assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED), "{case}");
        assert_eq!(world.said("API_KEY"), Some(words), "{case}");
        assert!(!world.saves.held(SLUG), "{case}");
    }

    // The first create fails: the second was never sent.
    let mut world = World::mixed();
    let attempt = world.press();
    let steps = world.saves.not_sent(attempt, "There is no link.".into());
    world.run(steps);
    assert_eq!(world.calls, calls(1, 0, 0, 0));
    assert_eq!(world.why(), &Why::Refused("There is no link.".into()));
    assert_eq!(world.said("TOKEN"), Some(STOP_NOTHING));
    assert_eq!(world.said("API_KEY"), Some(STOP_NOTHING));
    assert_eq!(world.left, Reads::default(), "the vault holds nothing");
}

/// A press that changes nothing uses the kept keys again: it names them by
/// id and incarnation, and creates nothing.
#[test]
fn a_retry_uses_the_kept_keys_and_creates_nothing() {
    let mut world = World::mixed();
    let attempt = world.applying();
    world.apply_answers(attempt, Answer::Declined);
    assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED));
    assert_eq!(
        world.approval(),
        Err(Blocked::Variables(variables::Blocked::CheckingKey(
            world.row("TOKEN")
        )))
    );
    let (token, api_key) = (id_of("TOKEN"), id_of("API_KEY"));
    world.vault_answers(&[(&token, INCARNATIONS[0]), (&api_key, INCARNATIONS[1])]);
    let attempt = world.press();
    let operation = world.operations.last().unwrap();
    assert_eq!(operation.kind, SAVE);
    let kept = format!("8:kept key32:{token}32:{}", INCARNATIONS[0]);
    assert!(operation.choice.contains(&kept), "{}", operation.choice);
    assert_eq!(world.calls, calls(2, 2, 1, 1), "no create, one more plan");
    assert_eq!(world.said("TOKEN"), None);
    let exact = world.exact();
    world.plan_answers(attempt, exact);
    world.apply_answers(attempt, Answer::Applied(GENERATION + 1));
    let program = world.saving.program().unwrap();
    assert_eq!(
        program.entry.env["TOKEN"],
        EnvValue::Vault(id_of("TOKEN")),
        "the kept key is the one written"
    );
    assert_eq!(world.calls, calls(2, 2, 2, 1));

    // A kept key that goes while its press is out ends the approval.
    let mut world = World::new();
    world.secret("TOKEN");
    let attempt = world.applying();
    world.apply_answers(attempt, Answer::Declined);
    world.vault_answers(&[(&token, INCARNATIONS[0])]);
    let attempt = world.press();
    world.left.vault = Some(world.variables.ask_vault());
    world.vault_answers(&[(&token, INCARNATIONS[1])]);
    let exact = world.exact();
    world.plan_answers(attempt, exact);
    assert_eq!(world.why(), &Why::Edited);
    assert_eq!(world.calls, calls(1, 2, 1, 2));
}

/// A renamed server or variable keeps a key of its own, and a changed value
/// under a used name is refused before the press.
#[test]
fn a_renamed_program_keeps_a_new_key_and_a_changed_value_is_refused() {
    let stopped = || {
        let mut world = World::new();
        world.secret("TOKEN");
        let attempt = world.applying();
        world.apply_answers(attempt, Answer::Declined);
        world.vault_answers(&[(&id_of("TOKEN"), INCARNATIONS[0])]);
        world
    };
    let mut world = stopped();
    world.form.edit_name("Notes");
    world.press();
    assert_eq!(world.calls.creates, 2);
    assert!(String::from_utf8_lossy(&world.creates[1]).contains("mcp-env-notes:TOKEN"));

    let mut world = stopped();
    let token = world.row("TOKEN");
    world.variables.edit_name(token, "KEY");
    world.press();
    assert_eq!(world.calls.creates, 2);
    assert!(String::from_utf8_lossy(&world.creates[1]).contains("mcp-env-notes-index:KEY"));

    let mut world = stopped();
    world.type_key(token_row(&world), "sentinel-key-5d2a-new");
    let blocked = world.approval().unwrap_err();
    assert_eq!(blocked.words(), Some(STOP_ALREADY));
    assert_eq!(world.calls.creates, 1);
}

fn token_row(world: &World) -> RowId {
    world.row("TOKEN")
}

/// No key's text is ever printed: only a create's own body holds it.
#[test]
fn no_key_shows_in_any_debug_output() {
    let mut world = World::mixed();
    let approval = world.approval().unwrap();
    let attempt = world.applying();
    world.apply_answers(attempt, Answer::Declined);
    let printed = format!("{approval:?} {} {:?}", world.printed, world.operations);
    assert!(printed.contains("hidden"), "the queue was printed");
    assert!(!printed.contains(SENTINEL));
    let bodies: Vec<u8> = world.creates.concat();
    assert_eq!(
        String::from_utf8_lossy(&bodies).matches(SENTINEL).count(),
        2
    );
}

/* -------------------------------------------------------------- changes */

/// Whatever the person changes while a create or the plan is out ends the
/// approval: no later write goes, and a plan that came back is discarded.
#[test]
fn a_change_ends_the_approval_before_the_next_write() {
    type Change = fn(&mut World);
    let changes: [(&str, Change); 9] = [
        ("a secret's text", |world| {
            let id = world.row("API_KEY");
            world.type_key(id, "sentinel-key-5d2a-b");
        }),
        ("a value", |world| {
            let id = world.row("REGION");
            world.variables.edit_value(id, "us");
        }),
        ("a row replaced", |world| {
            let id = world.row("REGION");
            world.variables.remove(id);
            world.plain("REGION", "eu");
        }),
        ("a row removed", |world| {
            let id = world.row("API_KEY");
            world.variables.remove(id);
        }),
        ("the program's name", |world| {
            world.form.edit_name("Notes Index");
        }),
        ("an argument", |world| world.form.add_arg()),
        ("the sandbox", |world| {
            let mut sandbox = world.form.sandbox().clone();
            sandbox.choose(Access::Full, world.form.offered());
            world.form.set_sandbox(sandbox);
        }),
        ("newer settings", |world| {
            let asked = world.form.ask_settings();
            world
                .form
                .settings_answered(asked, Some(&empty(GENERATION + 1)));
        }),
        ("secrets can't be kept any more", |world| {
            let asked = world.variables.ask_status();
            world
                .variables
                .status_answered(asked, Some(&status("unstamped")));
        }),
    ];
    for (case, change) in changes {
        let mut world = World::mixed();
        let token = world.row("TOKEN");
        let attempt = world.press();
        change(&mut world);
        world.keeps(attempt, "TOKEN", INCARNATIONS[0]);
        assert_eq!(world.calls, calls(1, 0, 0, 0), "{case}, during a create");
        assert_eq!(world.why(), &Why::Edited, "{case}");
        assert_eq!(world.variables.said(token), Some(STOP_NOT_USED), "{case}");

        let mut world = World::mixed();
        let attempt = world.planning();
        let exact = world.exact();
        change(&mut world);
        world.plan_answers(attempt, exact);
        assert_eq!(world.calls, calls(2, 1, 0, 1), "{case}, during the plan");
        assert_eq!(world.why(), &Why::Edited, "{case}");
    }
    assert_eq!(
        Why::Edited.words(),
        "You changed the program while it was being saved, so it wasn\u{2019}t saved."
    );
}

/// What was held as a secret when the computer turned out to keep none is
/// never planned as a plain value.
#[test]
fn an_erased_secret_is_never_planned() {
    let mut world = World::mixed();
    let asked = world.variables.ask_status();
    world
        .variables
        .status_answered(asked, Some(&status("unstamped")));
    assert_eq!(world.variables.secrets(), Secrets::Off);
    let blocked = world.approval().unwrap_err();
    assert_eq!(
        blocked,
        Blocked::Variables(variables::Blocked::ValueEmpty(world.row("TOKEN")))
    );
    assert_eq!(world.calls, Calls::default());
}

/* ----------------------------------------------------------------- plan */

/// The reviewed entry the plans below are checked against.
fn reviewed_entry() -> Entry {
    Entry {
        command: "notes-index".into(),
        args: vec!["--local".into()],
        env: BTreeMap::from([
            ("A/B~C".into(), EnvValue::Plain("eu".into())),
            ("TOKEN".into(), EnvValue::Vault(id_of("TOKEN"))),
        ]),
        access: Access::FoldersInternet,
        folders: vec![NOTES.into()],
        cwd: Some(NOTES.into()),
        limits: Limits::default(),
    }
}

/// The rows of that entry, as Subconscious escapes their paths.
fn reviewed_rows(first: bool) -> Vec<Value> {
    let mut rows = plan_rows(SLUG, &reviewed_entry().value(), first);
    for row in &mut rows {
        let path = row["path"].as_str().unwrap().replace("A/B~C", "A~1B~0C");
        row["path"] = json!(path);
    }
    rows
}

/// The digest was worked out apart from this app, by the rule in
/// `subc-config` 0.2.13: SHA-256 of the canonical JSON of the envelope.
#[test]
fn a_hidden_reference_is_known_by_its_digest() {
    let reference = json!({ "vault_ref": "apikey:mcp-env-notes:TOKEN" });
    let digest = "sha256:f9143721fd5f5b3cb12b0b00e35e5055b18244046804e73ee2db0560116e8c05";
    assert_eq!(reference_digest(&reference).as_deref(), Some(digest));
    assert_eq!(
        hidden("apikey:mcp-env-notes:TOKEN")["digest"],
        json!(digest)
    );
}

/// The first server on a computer, with a secret variable: the row of the
/// whole list holds the entry with its reference hidden.
#[test]
fn a_first_server_with_a_secret_variable_can_be_saved() {
    let entry = reviewed_entry();
    let rows = reviewed_rows(true);
    let whole = &rows[0]["new"]["value"][SLUG];
    assert_eq!(rows[0]["path"], "/servers");
    assert_eq!(whole["env"]["TOKEN"]["credential_ref"]["kind"], "redacted");
    assert!(makes_entry(&plan(&rows), SLUG, &entry));

    // Another key inside that one row is seen, though its own row is right.
    let mut other = rows.clone();
    other[0]["new"]["value"][SLUG]["env"]["TOKEN"]["credential_ref"] = hidden(&id_of("OTHER"));
    assert!(!makes_entry(&plan(&other), SLUG, &entry));

    // The same through the whole press.
    let mut world = World::new();
    world.secret("TOKEN");
    let attempt = world.planning();
    let rows = plan_rows(SLUG, &world.planned_entry(), true);
    world.plan_answers(attempt, Planned::Plans(vec![plan(&rows)]));
    world.apply_answers(attempt, Answer::Applied(GENERATION + 1));
    assert!(world.saving.program().is_some());
    assert_eq!(world.calls, calls(1, 1, 1, 0));
}

/// The plans that make exactly the entry, however they list it.
#[test]
fn a_plan_that_makes_exactly_the_entry_is_taken_however_it_lists_it() {
    let entry = reviewed_entry();
    let at = format!("/servers/{SLUG}");
    let whole = plan_row(&at, recorded(&entry.value()), "user");
    let env = |rows: Vec<Value>| -> Vec<Value> {
        let under = format!("{at}/env/");
        let mut rows: Vec<Value> = rows
            .into_iter()
            .filter(|row| !row["path"].as_str().unwrap().starts_with(&under))
            .collect();
        let env = recorded(&entry.value()["env"]);
        rows.push(plan_row(&format!("{at}/env"), env, "user"));
        rows
    };
    let without_defaults: Vec<Value> = reviewed_rows(false)
        .into_iter()
        .filter(|row| row["new_source"] == "user")
        .collect();
    let mut clear = reviewed_rows(false);
    for row in &mut clear {
        if row["new"]["kind"] == "redacted" {
            row["new"] = json!({ "kind": "value", "value": { "vault_ref": id_of("TOKEN") } });
        }
    }
    for (case, rows) in [
        ("one row for each value", reviewed_rows(false)),
        ("the first server", reviewed_rows(true)),
        ("no row for the defaults", without_defaults),
        ("one row for the entry", vec![whole]),
        ("one row for the variables", env(reviewed_rows(false))),
        ("the reference in the clear", clear),
    ] {
        assert!(makes_entry(&plan(&rows), SLUG, &entry), "{case}");
    }

    // A variable with the name of the settings' own member is no reference.
    let named = Entry {
        env: BTreeMap::from([("vault_ref".into(), EnvValue::Plain("eu".into()))]),
        ..entry
    };
    let row = |new: Value| plan_row(&at, new, "user");
    assert!(makes_entry(&plan(&[row(named.value())]), SLUG, &named));
    let mut other = named.value();
    other["env"]["vault_ref"]["value"] = json!("us");
    assert!(!makes_entry(&plan(&[row(other)]), SLUG, &named));
}

/// Any other plan sends no apply and one discard.
#[test]
fn a_plan_that_makes_anything_else_is_discarded() {
    type Alter = fn(&mut Value);
    fn rows(view: &mut Value) -> &mut Vec<Value> {
        view["plan"]["changeset"]["fields"].as_array_mut().unwrap()
    }
    fn at<'a>(view: &'a mut Value, member: &str) -> &'a mut Value {
        let path = format!("/servers/{SLUG}{member}");
        rows(view)
            .iter_mut()
            .find(|row| row["path"] == json!(path))
            .unwrap_or_else(|| panic!("a row at {path}"))
    }
    fn add(view: &mut Value, path: &str, new: Value, source: &str) {
        rows(view).push(plan_row(path, new, source));
    }
    let alters: [(&str, Alter); 25] = [
        ("another server", |view| {
            add(view, "/servers/other/command", json!("x"), "user")
        }),
        ("a server whose slug starts the same", |view| {
            add(view, "/servers/notes-index-2/command", json!("x"), "user")
        }),
        ("another setting", |view| {
            add(view, "/other", json!(1), "user")
        }),
        ("another module", |view| {
            at(view, "/command")["module_id"] = json!("other-module")
        }),
        ("a project", |view| {
            at(view, "/command")["project_id"] = json!("pj-1")
        }),
        ("another value", |view| {
            at(view, "/command")["new"]["value"] = json!("other")
        }),
        ("another sandbox", |view| {
            at(view, "/access")["new"]["value"] = json!("full")
        }),
        ("the sandbox by default", |view| {
            at(view, "/access")["new_source"] = json!("default")
        }),
        ("one more folder", |view| {
            at(view, "/folders")["new"]["value"] = json!([NOTES, "/home/ada"])
        }),
        ("a value left out", |view| {
            rows(view).retain(|row| row["path"] != json!(format!("/servers/{SLUG}/command")))
        }),
        ("the same row twice", |view| {
            let row = at(view, "/command").clone();
            rows(view).push(row);
        }),
        ("a hidden value", |view| {
            at(view, "/command")["new"] = hidden("x")
        }),
        ("a hidden default", |view| {
            at(view, "/idle_ttl_ms")["new"] = hidden("x")
        }),
        ("a hidden old value", |view| {
            at(view, "/command")["old"] = hidden("x")
        }),
        ("a later kind of value", |view| {
            at(view, "/command")["new"] = json!({ "kind": "later", "value": "notes-index" })
        }),
        ("another key", |view| {
            at(view, "/env/TOKEN/credential_ref")["new"] = hidden("apikey:other")
        }),
        ("a digest of nothing", |view| {
            at(view, "/env/TOKEN/credential_ref")["new"] =
                json!({ "kind": "redacted", "redacted": true })
        }),
        ("an entry that was there", |view| {
            at(view, "/command")["old"]["value"] = json!("old")
        }),
        ("a variable by default", |view| {
            add(
                view,
                &format!("/servers/{SLUG}/env/X/value"),
                json!("x"),
                "default",
            )
        }),
        ("a default that turns it off", |view| {
            at(view, "/disabled")["new"]["value"] = json!(true)
        }),
        ("a default the person's settings hold", |view| {
            at(view, "/deadline_ms")["new_source"] = json!("user")
        }),
        ("a default this app doesn't know", |view| {
            add(view, &format!("/servers/{SLUG}/later"), json!(1), "default")
        }),
        ("a refusal", |view| {
            view["refusals"] = json!([{
                "code": "value_invalid", "message": "no", "module_id": MODULE_ID, "path": "/x",
            }])
        }),
        ("another module's file", |view| {
            let files = &mut view["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"];
            let mut file = files[0].clone();
            file["module_id"] = json!("other-module");
            files.as_array_mut().unwrap().push(file);
        }),
        ("a project's file", |view| {
            view["plan"]["changeset"]["apply_plan"]["project_file_approvals"] =
                json!([{ "operation": "write" }])
        }),
    ];
    for (case, alter) in alters {
        let mut world = World::new();
        world.secret("TOKEN");
        let mut sandbox = world.form.sandbox().clone();
        sandbox.add_folder(NOTES);
        world.form.set_sandbox(sandbox);
        let attempt = world.planning();
        let mut altered = view(&plan_rows(SLUG, &world.planned_entry(), false));
        alter(&mut altered);
        world.plan_answers(attempt, Planned::Plans(vec![plan_of(&altered)]));
        assert_eq!(world.calls, calls(1, 1, 0, 1), "{case}");
        assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED), "{case}");
        let refused = case == "a refusal";
        assert_eq!(world.why() == &Why::Mismatch, !refused, "{case}");
        if refused {
            assert_eq!(
                world.why().words(),
                "The module refused part of this change, so none of it applied."
            );
        }
    }
    assert_eq!(
        Why::Mismatch.words(),
        "The change this computer prepared isn\u{2019}t the one you reviewed, so the program wasn\u{2019}t saved."
    );
}

/// The row of the whole list is right only for a first server: it goes from
/// empty to exactly this one.
#[test]
fn the_row_of_the_whole_list_is_only_for_the_first_server() {
    let entry = reviewed_entry();
    type Alter = fn(&mut Value);
    let alters: [(&str, Alter); 6] = [
        ("another server beside it", |row| {
            row["new"]["value"]["other"] = json!({ "command": "x" })
        }),
        ("servers were there", |row| {
            row["old"]["value"] = json!({ "other": { "command": "x" } })
        }),
        ("another member", |row| {
            row["new"]["value"][SLUG]["later"] = json!(1)
        }),
        ("another default than its own row", |row| {
            row["new"]["value"][SLUG]["deadline_ms"] = json!(5)
        }),
        ("a member left out", |row| {
            row["new"]["value"][SLUG]
                .as_object_mut()
                .unwrap()
                .remove("cwd");
        }),
        ("hidden whole", |row| row["new"] = hidden("x")),
    ];
    for (case, alter) in alters {
        let mut rows = reviewed_rows(true);
        alter(&mut rows[0]);
        assert!(!makes_entry(&plan(&rows), SLUG, &entry), "{case}");
    }
    // A plan that lists nothing makes nothing.
    assert!(!makes_entry(&plan(&[]), SLUG, &entry));
}

/// The defaults this app accepts are the ones the recorded schema declares,
/// but for the sandbox, which an entry always sets.
#[test]
fn the_defaults_are_the_recorded_schemas() {
    let declared: BTreeSet<String> = schema_defaults()
        .into_iter()
        .map(|(member, value)| {
            assert!(
                member == "access" || says_nothing(&member, &value),
                "{member}"
            );
            member
        })
        .collect();
    let known: BTreeSet<String> = DEFAULTED
        .iter()
        .chain(&["access"])
        .map(|member| (*member).to_owned())
        .collect();
    assert_eq!(declared, known);
}

/* ------------------------------------------------------ asking, stopping */

#[test]
fn the_review_says_the_computer_asks_only_when_that_is_known() {
    let mut world = World::new();
    assert_eq!(
        next_line(&world.variables),
        "This computer asks you to verify it\u{2019}s you. Next, choose which Fonsos can use the server."
    );
    let quiet = "Next, choose which Fonsos can use the server.";
    let asked = world.variables.ask_status();
    world
        .variables
        .status_answered(asked, Some(&status("unstamped")));
    assert_eq!(next_line(&world.variables), quiet);
    let asked = world.variables.ask_status();
    world.variables.status_answered(asked, None);
    assert_eq!(next_line(&world.variables), quiet);
    assert_eq!(next_line(&Variables::default()), quiet, "not read yet");
}

/// While the apply is out, the dialog says that this computer is asking the
/// person exactly when applying that plan makes it ask.
#[test]
fn applying_says_whether_this_computer_is_asking() {
    for (unstamped, tightening, asks) in [
        (false, None, true),
        (true, None, false),
        (false, Some(true), false),
    ] {
        let mut world = World::new();
        let attempt = world.press();
        let mut view = view(&plan_rows(SLUG, &world.planned_entry(), false));
        view["unstamped"] = json!(unstamped);
        view["tightening_only"] = json!(tightening);
        world.plan_answers(attempt, Planned::Plans(vec![plan_of(&view)]));
        assert_eq!(
            world.saves.progress(attempt),
            Some(Progress::Applying { asks })
        );
    }
}

#[test]
fn a_declined_check_keeps_everything() {
    let mut world = World::mixed();
    let before = world.shown().unwrap().reviewed.checked;
    let attempt = world.applying();
    world.apply_answers(attempt, Answer::Declined);
    assert_eq!(world.calls, calls(2, 1, 1, 1));
    assert_eq!(world.saving.program(), None);
    assert_eq!(
        world.why().words(),
        "You declined on this computer. The program wasn\u{2019}t saved."
    );
    assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED));
    assert_eq!(world.said("API_KEY"), Some(STOP_NOT_USED));
    world.vault_answers(&[
        (&id_of("TOKEN"), INCARNATIONS[0]),
        (&id_of("API_KEY"), INCARNATIONS[1]),
    ]);
    assert_eq!(world.shown().unwrap().reviewed.checked, before);
    assert!(world.approval().is_ok());
}

/// A changed settings file plans nothing again by itself: the form reads the
/// settings again, and the person presses again.
#[test]
fn changed_settings_are_read_again_and_wait_for_a_new_press() {
    for during_apply in [false, true] {
        let mut world = World::new();
        let discards = usize::from(during_apply);
        if during_apply {
            let attempt = world.applying();
            world.apply_answers(attempt, Answer::Changed);
        } else {
            let attempt = world.press();
            world.plan_answers(attempt, Planned::Changed);
        }
        let sent = calls(0, 1, discards, discards);
        assert_eq!(world.calls, sent);
        assert_eq!(
            world.why().words(),
            "The settings changed, so the program wasn\u{2019}t saved. Check it and save it again."
        );
        let asked = world.left.settings.expect("the settings are read again");
        assert_eq!(world.approval(), Err(Blocked::Rechecking));

        // An answer to a read the form passes over leaves it waiting.
        let newer = world.form.ask_settings();
        world
            .saving
            .settings_answered(&mut world.form, asked, Some(&empty(GENERATION + 1)));
        assert_eq!(world.approval(), Err(Blocked::Rechecking));
        // So does a failed one, which the form says, with Try again.
        world.saving.settings_answered(&mut world.form, newer, None);
        assert_eq!(world.form.settings_reading(), Reading::Failed);
        assert_eq!(world.approval().unwrap_err().words(), Some(NAMES_UNCHECKED));

        let asked = world.form.ask_settings();
        assert!(world.saving.settings_answered(
            &mut world.form,
            asked,
            Some(&empty(GENERATION + 1))
        ));
        assert_eq!(world.calls, sent, "nothing is sent by itself");
        world.press();
        let Request::UndoPlan { bases, .. } = world.settings.last().unwrap() else {
            panic!("a plan");
        };
        assert_eq!(bases[MODULE_ID], GENERATION + 1);
    }
}

#[test]
fn a_refused_plan_or_apply_says_why_in_subconsciouss_words() {
    let mut world = World::new();
    let attempt = world.press();
    world.plan_answers(attempt, plan_answer(Err(&refusal("module_ungated"))));
    assert_eq!(world.why().words(), "This module isn't managed here yet.");
    assert_eq!(world.calls, calls(0, 1, 0, 0));

    let mut world = World::new();
    let attempt = world.applying();
    world.apply_answers(attempt, apply_answer(Err(&refusal("plan_refused"))));
    assert_eq!(
        world.why().words(),
        "The module refused part of this change, so none of it applied."
    );
    assert_eq!(world.calls, calls(0, 1, 1, 1));
}

/// How the calls' results read, from recorded refusals. Whatever may have
/// reached Subconscious without an answer is lost, never refused.
#[test]
fn each_answer_reads_as_what_it_proves() {
    let recorded = |body: &[u8]| {
        let sample: Value = serde_json::from_slice(body).unwrap();
        refusal(sample["reply"]["code"].as_str().unwrap())
    };
    let changed = recorded(fixture_bytes!("config-settings-v1/plan-base-changed.json"));
    assert_eq!(plan_answer(Err(&changed)), Planned::Changed);
    let changed = recorded(fixture_bytes!("config-settings-v1/apply-changed.json"));
    assert_eq!(apply_answer(Err(&changed)), Answer::Changed);
    assert_eq!(
        apply_answer(Err(&refusal("operator_declined"))),
        Answer::Declined
    );
    assert_eq!(apply_answer(Ok(13)), Answer::Applied(13));
    for error in [lost(), CallError::NotSent("closed".into())] {
        assert_eq!(plan_answer(Err(&error)), Planned::Lost, "{error}");
        assert_eq!(apply_answer(Err(&error)), Answer::Lost, "{error}");
        assert_eq!(plan_stands(Err(&error)), None, "{error}");
    }
    let never = CallError::from(subc_protocol::FrameBuildError::BodyExceedsMax {
        body_len: 2,
        max: 1,
    });
    assert!(matches!(plan_answer(Err(&never)), Planned::Failed(_)));
    assert!(matches!(apply_answer(Err(&never)), Answer::Failed(_)));
    let gone = recorded(fixture_bytes!("config-settings-v1/revert-unknown.json"));
    assert_eq!(plan_stands(Err(&gone)), Some(false));
    assert_eq!(plan_stands(Ok(())), Some(true));
}

/* -------------------------------------------------------- lost answers */

#[test]
fn a_lost_plan_answer_means_nothing_was_saved() {
    let mut world = World::mixed();
    let attempt = world.planning();
    world.plan_answers(attempt, Planned::Lost);
    assert_eq!(world.calls, calls(2, 1, 0, 0), "no apply and no read");
    assert_eq!(world.why(), &Why::PlanLost);
    assert_eq!(world.why().words(), "The program wasn\u{2019}t saved.");
    assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED));
}

/// The settings hold the reviewed program only when the person's own hold
/// exactly the entry, and the ones in effect the same beside its defaults.
#[test]
fn only_the_whole_reviewed_entry_counts_as_held() {
    let entry = reviewed_entry();
    let value = entry.value();
    let saved = holding(SLUG, &value);
    assert!(holds_reviewed(&saved, SLUG, &entry));
    assert!(!holds_reviewed(&saved, "notes", &entry));
    assert!(!holds_reviewed(&empty(GENERATION), SLUG, &entry));

    type Alter = fn(&mut Value);
    let alters: [(&str, Alter); 6] = [
        ("other folders", |entry| {
            entry["folders"] = json!(["/home/ada"])
        }),
        (
            "another key",
            |entry| {
                entry["env"]["TOKEN"] = json!({ "credential_ref": { "vault_ref": "apikey:other" } })
            },
        ),
        ("another sandbox", |entry| entry["access"] = json!("full")),
        ("one more member", |entry| entry["disabled"] = json!(false)),
        ("one more variable", |entry| {
            entry["env"]["X"] = json!({ "value": "x" })
        }),
        ("a member left out", |entry| {
            entry.as_object_mut().unwrap().remove("cwd");
        }),
    ];
    for (case, alter) in alters {
        let mut other = value.clone();
        alter(&mut other);
        assert!(
            !holds_reviewed(&holding(SLUG, &other), SLUG, &entry),
            "{case}"
        );
        // Changed in one of the two alone.
        let mut own = saved.clone();
        own.layers[1].document["servers"][SLUG] = other.clone();
        assert!(!holds_reviewed(&own, SLUG, &entry), "{case}, own alone");
        let mut effective = saved.clone();
        effective.effective["servers"][SLUG] = in_effect(&other);
        if case != "one more member" {
            assert!(
                !holds_reviewed(&effective, SLUG, &entry),
                "{case}, in effect alone"
            );
        }
    }

    // What stands beside the entry must be a default that says nothing.
    let mut entry = entry;
    entry.args.clear();
    let saved = holding(SLUG, &entry.value());
    assert!(holds_reviewed(&saved, SLUG, &entry));
    for (member, value) in [("args", json!(["--all"])), ("disabled", json!(true))] {
        let mut other = saved.clone();
        other.effective["servers"][SLUG][member] = value;
        assert!(!holds_reviewed(&other, SLUG, &entry), "{member}");
    }
    let mut other = saved.clone();
    other
        .sources
        .insert(format!("/servers/{SLUG}/deadline_ms"), "project".into());
    assert!(!holds_reviewed(&other, SLUG, &entry));
}

/// A lost apply is settled by one read of the settings, which leads to no
/// write whatever it says.
#[test]
fn a_lost_apply_answer_reads_the_settings_once() {
    let lost_apply = || {
        let mut world = World::new();
        world.secret("TOKEN");
        let attempt = world.applying();
        world.apply_answers(attempt, Answer::Lost);
        let mut sent = calls(1, 1, 1, 0);
        sent.shows = 1;
        assert_eq!(world.calls, sent);
        assert_eq!(world.saves.progress(attempt), Some(Progress::Checking));
        assert_eq!(world.approval(), Err(Blocked::Pending));
        assert!(world.saves.held(SLUG));
        (world, attempt, sent)
    };

    let (mut world, _, sent) = lost_apply();
    let entry = world.planned_entry();
    world.settings_show(Ok(holding(SLUG, &entry)));
    assert_eq!(world.saving.program().unwrap().entry.value(), entry);
    assert_eq!(world.calls, sent);
    assert!(!world.saves.held(SLUG));

    // A change made in the settings file that waits is never this press's.
    for pending in [None, Some(DIGEST.to_owned())] {
        let (mut world, _, sent) = lost_apply();
        let mut show = empty(GENERATION);
        show.pending_plan = pending;
        world.settings_show(Ok(show));
        assert_eq!(world.why(), &Why::NotSaved);
        assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED));
        assert_eq!(world.calls, sent);
    }

    // Anything else doesn't tell, and Check again reads once more.
    let mut folders = entry.clone();
    folders["folders"] = json!([NOTES]);
    let mut half = holding(SLUG, &entry);
    half.layers[1].document = json!({ "servers": {} });
    let mut stale = empty(GENERATION);
    stale.file_error = serde_json::from_value(json!({ "code": "x", "message": "x" })).unwrap();
    let mut elsewhere = holding(SLUG, &entry);
    elsewhere.project_id = Some("pj-1".into());
    for (case, show) in [
        ("other folders", Ok(holding(SLUG, &folders))),
        ("in effect alone", Ok(half)),
        ("a file that can't be read", Ok(stale)),
        ("a project's settings", Ok(elsewhere)),
        ("a failed read", Err("no".to_owned())),
    ] {
        let (mut world, attempt, mut sent) = lost_apply();
        world.settings_show(show);
        let unsure = Some(Progress::Unsure { waiting: false });
        assert_eq!(world.saves.progress(attempt), unsure, "{case}");
        assert_eq!(world.calls, sent, "{case}");
        assert!(world.saves.held(SLUG), "{case}");
        let steps = world.saves.check_again(attempt);
        world.run(steps);
        assert!(world.saves.check_again(attempt).is_empty(), "one at a time");
        sent.shows += 1;
        assert_eq!(world.calls, sent, "{case}");
        world.settings_show(Ok(holding(SLUG, &entry)));
        assert!(world.saving.program().is_some(), "{case}");
    }
    assert_eq!(
        [CHECKING, CANT_TELL],
        [
            "No answer says whether the program was saved. Checking this computer\u{2019}s settings\u{2026}",
            "Couldn\u{2019}t tell whether the program was saved."
        ]
    );
}

/* --------------------------------------------------------------- links */

/// A link change is a lost answer in every phase, and the old link's answer
/// changes nothing when it still comes.
#[test]
fn a_link_change_loses_the_answer_in_every_phase() {
    // During a create.
    let mut world = World::mixed();
    let attempt = world.press();
    world.keeps(attempt, "TOKEN", INCARNATIONS[0]);
    world.link(Some(2));
    assert_eq!(world.calls, calls(2, 0, 0, 0));
    assert_eq!(world.why(), &Why::Key);
    assert_eq!(world.said("TOKEN"), Some(STOP_NOT_USED));
    assert_eq!(world.said("API_KEY"), Some(STOP_MAYBE));
    assert!(world.saves.held(SLUG), "until the request ends");
    world.keeps(attempt, "API_KEY", INCARNATIONS[1]);
    assert_eq!(world.calls, calls(2, 0, 0, 0));
    assert_eq!(world.said("API_KEY"), Some(STOP_MAYBE), "too late");
    assert!(!world.saves.held(SLUG));

    // During the plan.
    let mut world = World::mixed();
    let attempt = world.planning();
    let exact = world.exact();
    world.link(None);
    assert_eq!(world.why(), &Why::PlanLost);
    world.link(Some(2));
    world.plan_answers(attempt, exact);
    assert_eq!(world.calls, calls(2, 1, 0, 0));
    assert!(!world.saves.held(SLUG));
}

/// During an apply the plan is asked for on the new link, and then the
/// settings are read, once.
#[test]
fn a_link_change_during_an_apply_asks_for_the_plan_and_reads_the_settings() {
    let dropped = || {
        let mut world = World::new();
        let attempt = world.applying();
        world.link(None);
        assert_eq!(world.calls, calls(0, 1, 1, 0), "nothing to read on");
        assert_eq!(world.saves.progress(attempt), Some(Progress::Checking));
        world.link(Some(2));
        let mut sent = calls(0, 1, 1, 0);
        sent.plan_gets = 1;
        assert_eq!(world.calls, sent, "the settings wait for the plan");
        (world, attempt, sent)
    };
    let entry = {
        let (world, ..) = dropped();
        world.planned_entry()
    };

    for (stands, show, came_to) in [
        (Some(true), Ok(holding(SLUG, &entry)), "saved"),
        (Some(false), Ok(holding(SLUG, &entry)), "saved"),
        (None, Ok(holding(SLUG, &entry)), "saved"),
        (Some(false), Ok(empty(GENERATION)), "not saved"),
        (Some(true), Ok(empty(GENERATION)), "waiting"),
        (None, Ok(empty(GENERATION)), "can't tell"),
        (Some(true), Err("no".to_owned()), "can't tell"),
    ] {
        let (mut world, attempt, mut sent) = dropped();
        world.plan_read(stands);
        sent.shows = 1;
        assert_eq!(world.calls, sent);
        world.settings_show(show);
        assert_eq!(world.calls, sent, "no read leads to a write");
        let found = match world.saves.progress(attempt) {
            Some(Progress::Unsure { waiting: true }) => "waiting",
            Some(Progress::Unsure { waiting: false }) => "can't tell",
            None if world.saving.program().is_some() => "saved",
            None if world.why() == &Why::NotSaved => "not saved",
            other => panic!("{other:?}"),
        };
        assert_eq!(found, came_to, "{stands:?}");
        // The apply itself ends last, and changes nothing.
        assert!(world.saves.held(SLUG));
        world.apply_answers(attempt, Answer::Lost);
        assert_eq!(world.calls, sent);
        assert_eq!(
            world.saves.held(SLUG),
            found == "waiting" || found == "can't tell"
        );
    }
    assert_eq!(
        STILL_ASKING,
        "The program isn\u{2019}t saved yet. This computer is still waiting for you to verify it\u{2019}s you."
    );

    // The apply's answer comes first, and its read finds no link: it goes
    // once there is one, after the plan's.
    let mut world = World::new();
    let attempt = world.applying();
    world.apply_answers(attempt, Answer::Lost);
    let serial = world.reads.pop().unwrap();
    world.saves.read_not_sent(serial);
    world.link(None);
    world.link(Some(2));
    assert_eq!((world.calls.plan_gets, world.calls.shows), (1, 1));

    // A read lost with the link isn't sent again by itself, and its late
    // answer is nothing. Check again asks for the plan first.
    let serial = world.reads.pop().unwrap();
    world.link(Some(3));
    assert_eq!((world.calls.plan_gets, world.calls.shows), (1, 1));
    assert!(world.saves.plan_read(serial, Some(true)).is_empty());
    assert_eq!(
        world.saves.progress(attempt),
        Some(Progress::Unsure { waiting: false })
    );
    let steps = world.saves.check_again(attempt);
    world.run(steps);
    assert_eq!((world.calls.plan_gets, world.calls.shows), (2, 1));
}

/* -------------------------------------------------------------- closing */

/// Closing stops every step not yet sent. The request that is out holds the
/// slug until it ends, and its answer changes nothing in another opening.
#[test]
fn closing_sends_none_of_the_later_steps() {
    type Phase = fn(&mut World) -> u64;
    type Late = fn(&mut World, u64);
    let phases: [(&str, Phase, Late, Calls); 5] = [
        (
            "a create",
            |world| world.press(),
            |world, attempt| world.keeps(attempt, "TOKEN", INCARNATIONS[0]),
            calls(1, 0, 0, 0),
        ),
        (
            "the plan",
            World::planning,
            |world, attempt| {
                let exact = world.exact();
                world.plan_answers(attempt, exact);
            },
            calls(2, 1, 0, 0),
        ),
        (
            "the apply",
            World::applying,
            |world, attempt| world.apply_answers(attempt, Answer::Applied(GENERATION + 1)),
            calls(2, 1, 1, 0),
        ),
        (
            "a declined apply",
            World::applying,
            |world, attempt| world.apply_answers(attempt, Answer::Declined),
            calls(2, 1, 1, 0),
        ),
        (
            "a lost apply",
            World::applying,
            |world, attempt| world.apply_answers(attempt, Answer::Lost),
            calls(2, 1, 1, 0),
        ),
    ];
    for (case, phase, late, sent) in phases {
        let mut world = World::mixed();
        let attempt = phase(&mut world);
        world.close();
        // A new opening of the same program, on the same runtime.
        let opened = World::mixed();
        world.saving = opened.saving;
        world.form = opened.form;
        world.variables = opened.variables;
        world.fields = opened.fields;
        assert_eq!(world.saves.progress(attempt), None, "{case}");
        assert_eq!(world.approval(), Err(Blocked::Held), "{case}");
        late(&mut world, attempt);
        assert_eq!(world.calls, sent, "{case}");
        assert_eq!(world.saving.program(), None, "{case}");
        assert_eq!(world.saving.said(), None, "{case}");
        assert_eq!(world.said("TOKEN"), None, "{case}");
        assert!(!world.saves.held(SLUG), "{case}");
        assert!(world.approval().is_ok(), "{case}");
    }

    // With only a read out, nothing holds the slug.
    let mut world = World::new();
    let attempt = world.applying();
    world.apply_answers(attempt, Answer::Lost);
    world.close();
    assert!(!world.saves.held(SLUG));
    world.settings_show(Ok(empty(GENERATION)));
    assert_eq!(world.saving.said(), None);
}

/// A closed press that a link change also loses still sends nothing.
#[test]
fn closing_and_a_link_change_together_send_nothing() {
    let mut world = World::new();
    let attempt = world.applying();
    world.link(Some(2));
    assert_eq!(world.calls.plan_gets, 1);
    let serial = world.reads.pop().unwrap();
    world.close();
    assert!(world.saves.held(SLUG), "the apply hasn't ended");
    assert!(world.saves.plan_read(serial, Some(true)).is_empty());
    world.link(Some(3));
    assert_eq!((world.calls.plan_gets, world.calls.shows), (1, 0));
    world.apply_answers(attempt, Answer::Lost);
    assert!(!world.saves.held(SLUG));
}

/// The vault's id of a key is the one a receipt is judged against.
#[test]
fn a_keys_id_is_its_name_as_the_vault_writes_it() {
    assert_eq!(vault_id("mcp-env-notes-index:TOKEN"), id_of("TOKEN"));
}

#[test]
fn a_plan_that_says_nothing_to_approve_or_leaves_a_part_out_is_not_saved() {
    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut world = World::new();
        world.secret("TOKEN");
        let mut sandbox = world.form.sandbox().clone();
        sandbox.add_folder(NOTES);
        world.form.set_sandbox(sandbox);
        let attempt = world.planning();
        let mut altered = view(&plan_rows(SLUG, &world.planned_entry(), false));
        if kind == "nothing_to_approve" {
            altered["nothing_to_approve"] = json!(true);
        } else {
            altered["waiting_modules"] = json!([{
                "module_id": "occipital",
                "state": "off",
                "message": "Chat Views is off, so its changed settings wait until it runs again."
            }]);
        }
        world.plan_answers(attempt, Planned::Plans(vec![plan_of(&altered)]));
        assert_eq!(world.calls, calls(1, 1, 0, 1), "{kind}");
        assert!(world.why() == &Why::Mismatch, "{kind}");
        assert!(world.saving.program().is_none(), "{kind}");
    }
}
