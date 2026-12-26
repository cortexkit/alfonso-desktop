//! The check every plan passes before it can be approved: the five worked
//! examples Subconscious publishes for `config.plan`, the pinned tightening
//! map-entry add, and the plans that look right but change something else.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::admission::{Evidence, Request, Verdict, admit, budget_edit_fits};
use super::test_plans::{Synthetic, row};
use super::*;
use crate::panes::settings::editing::join;
use crate::panes::settings::levels::{Half, Read, Reads, test_data};
use crate::wire::projects::{Listing, Project};
use crate::wire::settings::{
    DraftPart, EditAction, Level, ModuleRow, Modules, PlanView, decode_modules, decode_schema,
    plan_request,
};

const DIGEST: &str = "sha256:reviewed";
/// The window that begins every review here.
const HERE: Owner = Owner(1);

/// One module's settings as read at one level: its schema, the shown read
/// and the read through the levels above, at one base generation. The
/// registry lists projects A and B in workspace W and Elsewhere in X.
struct Case {
    state: SettingsState,
    reads: Reads,
    key: DraftKey,
    read: Read,
    generation: u64,
}

impl Case {
    fn new(module: &str, level: Level, properties: Value) -> Self {
        Self::keyed(DraftKey::new(module, level), properties)
    }

    fn keyed(key: DraftKey, properties: Value) -> Self {
        Self::listed(key, properties, &test_data::registry(), 1)
    }

    /// A case whose read began with `projects` as the registry's listing
    /// `registry_read`; 0 for none yet.
    fn listed(key: DraftKey, properties: Value, projects: &[Project], registry_read: u64) -> Self {
        let module = key.module_id.clone();
        let schema = json!({
            "module_id": module, "schema_digest": "digest",
            "schema": {"type": "object", "properties": properties}
        });
        let mut state = SettingsState::default();
        state.schemas.insert(
            module,
            Ok(decode_schema(&serde_json::to_vec(&schema).unwrap()).unwrap()),
        );
        let mut reads = Reads::default();
        let read = reads
            .begin(key.clone(), None, projects, registry_read)
            .unwrap();
        Self {
            state,
            reads,
            key,
            read,
            generation: 0,
        }
    }

    /// Answer the read at `generation`: the shown half's effective values
    /// and sources, then the half above's.
    fn read(mut self, generation: u64, shown: (Value, Value), above: (Value, Value)) -> Self {
        self.generation = generation;
        let read = self.read.clone();
        self.answer(&read, generation, shown, above);
        self
    }

    fn answer(
        &mut self,
        read: &Read,
        generation: u64,
        shown: (Value, Value),
        above: (Value, Value),
    ) {
        assert_eq!(self.reply(read, generation, shown, above), [true, true]);
    }

    /// Deliver both halves of `read`'s answer; whether each was taken.
    fn reply(
        &mut self,
        read: &Read,
        generation: u64,
        shown: (Value, Value),
        above: (Value, Value),
    ) -> [bool; 2] {
        [(Half::Shown, shown), (Half::Above, above)].map(|(half, (effective, sources))| {
            let show = test_data::show(read, half, generation, effective, sources);
            self.reads.receive(&mut self.state, read, half, Some(show))
        })
    }

    /// Begin reading the level again.
    fn again(&mut self) -> Read {
        self.reads
            .begin(self.key.clone(), None, &test_data::registry(), 1)
            .unwrap()
    }

    /// Read the level again, with these replies.
    fn read_again(
        &mut self,
        generation: u64,
        shown: (Value, Value),
        above: (Value, Value),
    ) -> Read {
        let read = self.again();
        self.answer(&read, generation, shown, above);
        read
    }

    fn set(&self, path: &str, value: Value) -> Edit {
        self.key.edit(path.into(), EditAction::Set(value))
    }

    fn remove(&self, path: &str) -> Edit {
        self.key.edit(path.into(), EditAction::Remove)
    }

    /// The plan envelope for this level with these rows.
    fn plan(&self, rows: Value) -> PlanView {
        Synthetic::for_key(&self.key).fields(rows).plan(DIGEST)
    }

    fn admit(&self, edits: &[Edit], plan: &PlanView) -> Verdict {
        let evidence =
            Evidence::of(&self.state, &self.reads, &self.key, edits).expect("a ready read");
        admit(
            &Request {
                key: &self.key,
                generation: self.generation,
                edits,
                media: None,
                evidence: &evidence,
            },
            plan,
            &self.state,
            &self.reads,
        )
    }

    /// Hold `edits` in the level's draft and begin its review.
    fn review(&mut self, edits: &[(&str, Value)]) -> (LevelReview, PlanId) {
        for (path, value) in edits {
            assert!(
                self.state
                    .draft_forms(&self.key)
                    .unwrap()
                    .stage(path, EditAction::Set(value.clone()))
            );
        }
        let mut review = LevelReview::default();
        let id = review
            .begin(&self.state, &self.reads, &self.key, HERE)
            .unwrap()
            .id;
        (review, id)
    }

    /// The Approve the card offers: the review it is for and what a press
    /// of it authorizes.
    fn approve(&self, review: &LevelReview) -> Option<(PlanId, Operation)> {
        review
            .card(&self.state, &self.reads, &self.key, HERE)?
            .approve
            .map(|approve| (approve.plan, approve.operation))
    }
}

fn value(value: Value) -> Option<Value> {
    Some(value)
}

/// A user row of `module` at `path`, sides as `(value, source)`.
fn user_row(module: &str, path: &str, old: (Value, &str), new: (Value, &str)) -> Value {
    row(
        module,
        None,
        path,
        (value(old.0), old.1),
        (value(new.0), new.1),
    )
}

/// A map of entries that each hold one ordered list, as Subconscious's
/// worked examples declare it.
fn rules() -> Value {
    json!({"rules": {"type": "object", "patternProperties": {"^.+$": {
        "type": "object", "properties": {"hosts": {"type": "array", "items": {"type": "string"}}}
    }}}})
}

const PERSONAL_PROJECT: &str = "pj-0123456789abcdef";
const OTHER_PERSONAL_PROJECT: &str = "pj-fedcba9876543210";
const PERSONAL_MAP: &str = "/background/maintenance";
const PERSONAL_ENTRY: &str = "/background/maintenance/pj-0123456789abcdef";
const PERSONAL_CHILD: &str = "/background/maintenance/pj-0123456789abcdef/enabled";
const OTHER_PERSONAL_CHILD: &str = "/background/maintenance/pj-fedcba9876543210/enabled";
const PERSONAL_BRANCHES: &str = "/background/maintenance/pj-0123456789abcdef/branches";
const ORDINARY_SIBLING: &str = "/background/ordinary";

fn personal_properties(apply: &str) -> Value {
    json!({"background": {"type":"object", "properties": {
        "ordinary": {"type":"boolean", "default":false},
        "maintenance": {
            "type":"object", "x-ck-key-kind":"project_ref", "x-ck-layers":["user"],
            "x-ck-apply":apply, "patternProperties":{"^pj-[0-9a-f]{16}$":{
                "type":"object", "x-ck-layers":["user"], "x-ck-apply":"live", "properties": {
                    "enabled": {"type":"boolean", "default":false, "x-ck-layers":["user"], "x-ck-apply":"live"},
                    "branches": {"type":"array", "items":{"type":"string"}, "x-ck-layers":["user"], "x-ck-apply":"live"},
                    "restart": {"type":"boolean", "x-ck-layers":["user"], "x-ck-apply":"restart"}
                }
            }}
        }
    }}})
}

fn personal_case(key: DraftKey, apply: &str) -> Case {
    let listing: Listing = serde_json::from_value(json!({"projects":[
        {"projectId": PERSONAL_PROJECT, "name":"First", "workspaceId":"W"},
        {"projectId": OTHER_PERSONAL_PROJECT, "name":"Second", "workspaceId":"W"}
    ], "workspaces":[{"workspaceId":"W", "name":"Studio"}]}))
    .unwrap();
    let projects = listing.projects.as_deref().unwrap();
    let saved = json!({"background": {"ordinary":false, "maintenance": {
        PERSONAL_PROJECT:{"enabled":false, "branches":["main"]},
        OTHER_PERSONAL_PROJECT:{"enabled":false}
    }}});
    let mut case = Case::listed(key, personal_properties(apply), projects, 1).read(
        0,
        (
            saved.clone(),
            json!({PERSONAL_CHILD:"user", ORDINARY_SIBLING:"user"}),
        ),
        (json!({}), json!({})),
    );
    test_data::layer(
        &mut case.state.show_pairs.get_mut(&case.key).unwrap().shown,
        "user",
        None,
        None,
        saved,
    );
    case.reads.listed(projects, 1);
    case.reads.personal_registry(Some(&listing));
    case.reads.personal_watch(true);
    case
}

fn assert_no_personal_plan(case: &Case) {
    assert!(case.state.draft_plan_inputs(&case.key).is_none());
    let mut review = LevelReview::default();
    assert!(
        review
            .begin(&case.state, &case.reads, &case.key, HERE)
            .is_err()
    );
    assert!(review.unsent().is_none());
    assert!(case.approve(&review).is_none());
}

#[test]
fn personal_project_rejects_non_user_keys_at_staging_and_admission() {
    for level in [
        Level::Project(PERSONAL_PROJECT.into()),
        Level::Workspace("W".into()),
    ] {
        let key = DraftKey::new("demo", level)
            .with_part(DraftPart::PersonalProject(PERSONAL_PROJECT.into()));
        let mut case = personal_case(key, "live");
        let edit = case.set(PERSONAL_CHILD, json!(true));
        let mut forms = case.state.draft_forms(&case.key).unwrap();
        assert!(
            !forms.stage(&edit.path, edit.action.clone()),
            "{:?}",
            case.key.level
        );
        assert!(forms.draft().is_empty());
        assert_eq!(
            case.admit(&[edit], &case.plan(json!([]))),
            Verdict::Mismatch
        );
        assert_no_personal_plan(&case);
    }
}

#[test]
fn personal_project_plan_admission_rejects_every_routing_field() {
    let mut case = personal_case(DraftKey::personal_project("demo", PERSONAL_PROJECT), "live");
    let plan = case.plan(json!([user_row(
        "demo",
        PERSONAL_CHILD,
        (json!(false), "user"),
        (json!(true), "user")
    )]));
    let edit = case.set(PERSONAL_CHILD, json!(true));
    for (project_id, workspace_id) in [
        (Some(PERSONAL_PROJECT), None),
        (Some(OTHER_PERSONAL_PROJECT), None),
        (None, Some("W")),
    ] {
        assert_eq!(
            case.admit(
                &[Edit {
                    project_id: project_id.map(str::to_owned),
                    workspace_id: workspace_id.map(str::to_owned),
                    ..edit.clone()
                }],
                &plan
            ),
            Verdict::Mismatch,
            "{project_id:?}, {workspace_id:?}"
        );
        assert_no_personal_plan(&case);
    }
    let proof = case.reads.personal_proof(&case.state, &case.key).unwrap();
    assert_eq!(
        case.reads.edit_personal(&mut case.state, &proof, |forms| {
            forms.stage(PERSONAL_CHILD, EditAction::Set(json!(true)))
        }),
        Some(true)
    );
    assert_eq!(
        case.state.drafts[&case.key].held(),
        std::slice::from_ref(&edit)
    );
    assert_eq!(case.admit(&[edit], &plan), Verdict::Admitted);
    let mut review = LevelReview::default();
    let request = review
        .begin(&case.state, &case.reads, &case.key, HERE)
        .unwrap();
    assert_eq!(
        serde_json::to_value(&request.edits).unwrap(),
        json!([
            {"module_id":"demo", "layer":"user", "path":PERSONAL_CHILD, "set":true}
        ])
    );
}

#[test]
fn personal_project_module_edits_cannot_touch_a_marked_map_or_its_ancestors() {
    for apply in ["live", "restart"] {
        let mut case = personal_case(DraftKey::new("demo", Level::User), apply);
        for (path, value) in [
            ("/background", json!({"ordinary": true})),
            (PERSONAL_MAP, json!({})),
            (PERSONAL_ENTRY, json!({"enabled": true})),
            (PERSONAL_CHILD, json!(true)),
        ] {
            for edit in [case.set(path, value), case.remove(path)] {
                let mut forms = case.state.draft_forms(&case.key).unwrap();
                assert!(!forms.stage(path, edit.action.clone()), "{apply} {edit:?}");
                assert!(forms.draft().is_empty());
                assert_eq!(
                    case.admit(&[edit], &case.plan(json!([]))),
                    Verdict::Mismatch
                );
                assert_no_personal_plan(&case);
            }
        }
        let mut forms = case.state.draft_forms(&case.key).unwrap();
        assert!(forms.stage(ORDINARY_SIBLING, EditAction::Set(json!(true))));
        let edit = case.state.drafts[&case.key].held()[0].clone();
        assert_eq!(edit.path, ORDINARY_SIBLING);
        assert_eq!(
            case.admit(
                &[edit],
                &case.plan(json!([user_row(
                    "demo",
                    ORDINARY_SIBLING,
                    (json!(false), "user"),
                    (json!(true), "user")
                )]))
            ),
            Verdict::Admitted
        );
    }
}

#[test]
fn personal_project_edits_are_one_child_of_the_bound_id() {
    let mut case = personal_case(DraftKey::personal_project("demo", PERSONAL_PROJECT), "live");
    for (path, value) in [
        (PERSONAL_MAP, json!({})),
        (PERSONAL_ENTRY, json!({"enabled":true})),
        (OTHER_PERSONAL_CHILD, json!(true)),
        (
            "/background/maintenance/pj-0123456789abcdef/restart",
            json!(true),
        ),
        (
            "/background/maintenance/pj-0123456789abcdef/branches/0",
            json!("other"),
        ),
        (ORDINARY_SIBLING, json!(true)),
    ] {
        for edit in [case.set(path, value), case.remove(path)] {
            let mut forms = case.state.draft_forms(&case.key).unwrap();
            assert!(!forms.stage(path, edit.action.clone()), "{edit:?}");
            assert!(forms.draft().is_empty());
            assert_eq!(
                case.admit(&[edit], &case.plan(json!([]))),
                Verdict::Mismatch
            );
        }
    }
    assert_no_personal_plan(&case);
    let mut forms = case.state.draft_forms(&case.key).unwrap();
    assert!(forms.stage(PERSONAL_CHILD, EditAction::Remove));
    assert!(forms.stage(PERSONAL_BRANCHES, EditAction::Set(json!([]))));
    assert_eq!(
        plan_request(forms.draft().held(), BTreeMap::new())["edits"],
        json!([
            {"module_id":"demo", "layer":"user", "path":PERSONAL_CHILD, "remove":true},
            {"module_id":"demo", "layer":"user", "path":PERSONAL_BRANCHES, "set":[]}
        ])
    );
}

#[test]
fn personal_project_schema_replacement_does_not_migrate_or_restore_edits() {
    use crate::panes::settings::state::take_schema;

    let personal = DraftKey::personal_project("demo", PERSONAL_PROJECT);
    let module = DraftKey::new("demo", Level::User);
    let mut case = personal_case(module.clone(), "live");
    let marked = case.state.schemas["demo"].as_ref().unwrap().clone();
    let mut properties = personal_properties("live");
    properties["background"]["properties"]["maintenance"]
        .as_object_mut()
        .unwrap()
        .remove("x-ck-key-kind");
    let unmarked = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id":"demo", "schema_digest":"unmarked",
            "schema":{"type":"object", "properties":properties}
        }))
        .unwrap(),
    )
    .unwrap();
    let pair = case.state.show_pairs[&module].clone();
    case.state.show_pairs.insert(personal.clone(), pair.clone());
    let mut forms = case.state.draft_forms(&personal).unwrap();
    assert!(forms.stage(PERSONAL_CHILD, EditAction::Set(json!(true))));
    case.state.show_pairs.remove(&personal);
    assert!(take_schema(
        &mut case.state,
        "demo".into(),
        Ok(unmarked.clone())
    ));
    let draft = &case.state.drafts[&personal];
    assert!(draft.schema_notice().is_some());
    assert!(draft.held().is_empty());

    let mut forms = case.state.draft_forms(&module).unwrap();
    assert!(forms.stage(PERSONAL_CHILD, EditAction::Set(json!(true))));
    assert!(forms.stage(ORDINARY_SIBLING, EditAction::Set(json!(true))));
    assert!(take_schema(&mut case.state, "demo".into(), Ok(marked)));
    let draft = &case.state.drafts[&module];
    assert!(draft.schema_notice().is_some());
    assert_eq!(
        draft.held(),
        &[module.edit(ORDINARY_SIBLING.into(), EditAction::Set(json!(true)))]
    );
    assert!(case.state.accept_shows(personal.clone(), pair));
    assert!(case.state.drafts[&personal].held().is_empty());
    assert!(case.state.draft_plan_inputs(&personal).is_none());
}

#[test]
fn personal_project_draft_keys_keep_their_own_plan_inputs() {
    let budget = crate::panes::spending::settings::key();
    let module_id = budget.module_id.as_str();
    let personal = DraftKey::personal_project(module_id, PERSONAL_PROJECT);
    let other = DraftKey::personal_project(module_id, OTHER_PERSONAL_PROJECT);
    let everywhere = DraftKey::new(module_id, Level::User);
    let project_file = DraftKey::new(module_id, Level::Project(PERSONAL_PROJECT.into()));
    let mut case = personal_case(personal.clone(), "live");
    let mut properties = personal_properties("live");
    properties["spend_limits"] = json!({"type":"object", "properties":{
        "overall":{"type":"object", "properties":{"day_usd":{"type":"number"}}}
    }});
    let schema = decode_schema(
        &serde_json::to_vec(&json!({
            "module_id":module_id, "schema_digest":"example",
            "schema":{"type":"object", "properties":properties}
        }))
        .unwrap(),
    )
    .unwrap();
    case.state.schemas.insert(module_id.into(), Ok(schema));
    let cases = [
        (personal.clone(), PERSONAL_CHILD, json!(true)),
        (other, OTHER_PERSONAL_CHILD, json!(true)),
        (everywhere, ORDINARY_SIBLING, json!(true)),
        (
            budget.clone(),
            "/spend_limits/overall",
            json!({"day_usd":5}),
        ),
    ];
    for (key, path, value) in &cases {
        let pair = personal_case(key.clone(), "live")
            .state
            .show_pairs
            .remove(key)
            .unwrap();
        case.state.show_pairs.insert(key.clone(), pair);
        assert!(
            case.state
                .draft_forms(key)
                .unwrap()
                .stage(path, EditAction::Set(value.clone()))
        );
    }
    for (key, path, value) in cases {
        let (_, edits) = case.state.draft_plan_inputs(&key).unwrap();
        assert_eq!(
            edits,
            [key.edit(path.into(), EditAction::Set(value)).config_edit()]
        );
    }

    let pair = personal_case(project_file.clone(), "live")
        .state
        .show_pairs
        .remove(&project_file)
        .unwrap();
    case.state.show_pairs.insert(project_file.clone(), pair);
    assert!(case.state.draft_forms(&project_file).is_none());
    assert!(!case.state.drafts.contains_key(&project_file));
    assert!(LevelReview::default().discard_draft(&mut case.state, &personal, HERE));
    let action = EditAction::Set(json!(true));
    assert!(
        case.state
            .draft_forms(&project_file)
            .unwrap()
            .stage(ORDINARY_SIBLING, action.clone())
    );
    let (_, edits) = case.state.draft_plan_inputs(&project_file).unwrap();
    assert_eq!(
        edits,
        [project_file
            .edit(ORDINARY_SIBLING.into(), action)
            .config_edit()]
    );
}

/// Example 1: reorder a list under a map key holding `/` and `~`, which is
/// the one escaped segment `a~1b~0c` in the request and in the plan.
#[test]
fn plan_example_reorder_under_an_escaped_key_is_admitted_and_no_other_order_is() {
    let case = Case::new("demo", Level::User, rules()).read(
        0,
        (
            json!({"rules": {"a/b~c": {"hosts": ["x", "y"]}}}),
            json!({"/rules/a~1b~0c/hosts": "user"}),
        ),
        (json!({}), json!({})),
    );
    let path = join(&join("/rules", "a/b~c"), "hosts");
    assert_eq!(path, "/rules/a~1b~0c/hosts");
    let edits = [case.set(&path, json!(["y", "x"]))];
    assert_eq!(
        plan_request(&edits, [("demo".into(), 0)].into())["edits"][0]["path"],
        "/rules/a~1b~0c/hosts"
    );
    let reordered = |new: Value| {
        case.plan(json!([user_row(
            "demo",
            "/rules/a~1b~0c/hosts",
            (json!(["x", "y"]), "user"),
            (new, "user")
        )]))
    };
    let plan = reordered(json!(["y", "x"]));
    assert_eq!(plan.fields[0].path, path);
    assert_eq!(case.admit(&edits, &plan), Verdict::Admitted);
    assert_eq!(
        case.admit(&edits, &reordered(json!(["x", "y"]))),
        Verdict::Mismatch,
        "the list in another order is not the edit"
    );
    let item = case.plan(json!([user_row(
        "demo",
        "/rules/a~1b~0c/hosts/0",
        (json!("x"), "user"),
        (json!("y"), "user")
    )]));
    assert_eq!(
        case.admit(&edits, &item),
        Verdict::Mismatch,
        "a list is one row"
    );
}

/// The daemon reports a change to the whole opaque array. With no saved
/// value or schema default it reports null, not an empty array, and no
/// additional row for the absent parent or its defaulted sibling.
#[test]
fn recorded_array_edits_distinguish_absence_from_an_empty_default_and_a_saved_rule() {
    let default = (
        json!({"preview_rules": []}),
        json!({"/preview_rules":"default"}),
    );
    let empty = (json!({}), json!({}));
    let saved = json!([{"id":"preview-1","category":"illustration","amount_nanos":2_000_000_000}]);
    for (recording, path, shown, above, old, source) in [
        (
            fixture!("config-settings-v1/plan-edit-opaque-json-first.json"),
            "/preview_rules",
            default.clone(),
            default.clone(),
            json!([]),
            "default",
        ),
        (
            fixture!("config-settings-v1/plan-edit-opaque-json-amount.json"),
            "/preview_rules",
            (
                json!({"preview_rules":saved}),
                json!({"/preview_rules":"user"}),
            ),
            default,
            saved,
            "user",
        ),
        (
            fixture!("config-settings-v1/plan-edit-opaque-json-no-default.json"),
            "/budget/rules",
            empty.clone(),
            empty,
            Value::Null,
            "default",
        ),
    ] {
        let sample: Value = serde_json::from_str(recording).unwrap();
        let plan =
            crate::wire::settings::decode_plan(&serde_json::to_vec(&sample["reply"]).unwrap())
                .unwrap();
        let [field] = plan.fields.as_slice() else {
            panic!("expected one whole-array edit for {path}")
        };
        let set = &sample["request"]["edits"][0]["set"];
        assert!(set.is_array());
        assert_eq!(field.path, path);
        assert_eq!(field.old.as_ref(), Some(&old));
        assert_eq!(field.old_source.as_deref(), Some(source));
        assert_eq!(field.new.as_ref(), Some(set));
        assert_eq!(field.new_source.as_deref(), Some("user"));
        let previous = &plan.raw["plan"]["changeset"]["apply_plan"]["previous"];
        let properties = &previous[r#"{"Declaration":"demo"}"#]["value"]["value"]["value"]["schema"]
            ["properties"];
        assert!(properties.is_object());
        let case = Case::new("demo", Level::User, properties.clone()).read(0, shown, above);
        let edits = [case.set(path, set.clone())];
        assert_eq!(
            case.admit(&edits, &plan),
            Verdict::Admitted,
            "{path} from {old}"
        );
        let mut wrong = plan.clone();
        wrong.fields[0].old = Some(if old.is_null() {
            json!([])
        } else {
            Value::Null
        });
        assert_eq!(
            case.admit(&edits, &wrong),
            Verdict::Mismatch,
            "{path} from {old}"
        );
    }
}

/// Example 2: the first child of an empty object gives the object's own
/// row, `{}` becoming the filled object, and the child's from absent. The
/// reverse gives both rows back. Their enclosing object's source is not
/// compared: Subconscious gives it as `default` while the read says `user`.
#[test]
fn plan_example_first_child_of_an_empty_object_and_its_reverse_are_admitted() {
    let case = Case::new("demo", Level::User, rules()).read(
        0,
        (json!({"rules": {"k": {}}}), json!({"/rules/k": "user"})),
        (json!({}), json!({})),
    );
    let edits = [case.set("/rules/k/hosts", json!(["x"]))];
    let object = |new: Value| {
        row(
            "demo",
            None,
            "/rules/k",
            (value(json!({})), "default"),
            (value(new), "user"),
        )
    };
    let child = row(
        "demo",
        None,
        "/rules/k/hosts",
        (Some(Value::Null), "default"),
        (value(json!(["x"])), "user"),
    );
    let both = case.plan(json!([object(json!({"hosts": ["x"]})), child.clone()]));
    assert_eq!(case.admit(&edits, &both), Verdict::Admitted);
    assert_eq!(
        case.admit(&edits, &case.plan(json!([child.clone()]))),
        Verdict::Unverified,
        "the object's own row is part of the change"
    );
    // A malformed ancestor: the object's new value carries a sibling the
    // edit never made.
    let sibling = case.plan(json!([
        object(json!({"hosts": ["x"], "other": 1})),
        child.clone()
    ]));
    assert_eq!(case.admit(&edits, &sibling), Verdict::Mismatch);
    let ancestor = case.plan(json!([
        object(json!({"hosts": ["x"]})),
        child.clone(),
        user_row(
            "demo",
            "/rules",
            (json!({"k": {}}), "user"),
            (json!({"k": {"hosts": ["x"]}}), "user")
        )
    ]));
    assert_eq!(case.admit(&edits, &ancestor), Verdict::Mismatch);

    let reverse = Case::new("demo", Level::User, rules()).read(
        0,
        (
            json!({"rules": {"k": {"hosts": ["x"]}}}),
            json!({"/rules/k/hosts": "user"}),
        ),
        (json!({}), json!({})),
    );
    let edits = [reverse.remove("/rules/k/hosts")];
    let emptied = |new_source: &str| {
        reverse.plan(json!([
            row(
                "demo",
                None,
                "/rules/k",
                (value(json!({"hosts": ["x"]})), "default"),
                (value(json!({})), "user")
            ),
            row(
                "demo",
                None,
                "/rules/k/hosts",
                (value(json!(["x"])), "user"),
                (Some(Value::Null), new_source)
            )
        ]))
    };
    assert_eq!(
        reverse.admit(&edits, &emptied("default")),
        Verdict::Admitted
    );
    assert_eq!(
        reverse.admit(&edits, &emptied("user")),
        Verdict::Mismatch,
        "an absent side has no source but the default"
    );
}

/// Example 3: writing the inherited default keeps the value and changes its
/// source, which is a change.
#[test]
fn plan_example_same_value_source_change_counts() {
    let read = (json!({"min_chars": 250}), json!({"/min_chars": "default"}));
    let case = Case::new(
        "demo",
        Level::User,
        json!({"min_chars": {"type": "integer", "default": 250}}),
    )
    .read(0, read.clone(), read);
    let edits = [case.set("/min_chars", json!(250))];
    let source = |new: &str| {
        case.plan(json!([user_row(
            "demo",
            "/min_chars",
            (json!(250), "default"),
            (json!(250), new)
        )]))
    };
    assert_eq!(case.admit(&edits, &source("user")), Verdict::Admitted);
    assert_eq!(case.admit(&edits, &source("default")), Verdict::Mismatch);
    assert_eq!(
        case.admit(&edits, &case.plan(json!([]))),
        Verdict::Unverified,
        "a source change with no row is not nothing"
    );
}

fn limit() -> Value {
    json!({"limit": {"type": "integer", "default": 1}})
}

/// Example 4: an Everywhere edit changes the global view; project A keeps
/// its own value, so no row for it is missing. A registered project that
/// shows the same change is admitted; one the registry doesn't list can't
/// be checked.
#[test]
fn plan_example_global_row_stands_without_a_row_for_a_shadowing_project() {
    let case = Case::new("a", Level::User, limit()).read(
        0,
        (json!({"limit": 2}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    let edits = [case.set("/limit", json!(8))];
    let change = |project: Option<&str>| {
        row(
            "a",
            project,
            "/limit",
            (value(json!(2)), "user"),
            (value(json!(8)), "user"),
        )
    };
    let mut global = case.plan(json!([change(None)]));
    // The view's base revision is another counter than the generation.
    global.base_revision = 99;
    assert_eq!(case.admit(&edits, &global), Verdict::Admitted);
    let project_b = case.plan(json!([change(None), change(Some("B"))]));
    assert_eq!(case.admit(&edits, &project_b), Verdict::Admitted);
    let foreign = case.plan(json!([change(None), change(Some("Z"))]));
    assert_eq!(case.admit(&edits, &foreign), Verdict::Unverified);
    let named = Synthetic::for_key(&case.key)
        .fields(json!([change(None)]))
        .set("/affected_projects", json!(["Z"]))
        .plan(DIGEST);
    assert_eq!(case.admit(&edits, &named), Verdict::Unverified);
    assert_eq!(
        case.admit(&edits, &case.plan(json!([change(Some("B"))]))),
        Verdict::Unverified,
        "nothing hides the global view, so its row must be there"
    );
}

fn workspace_case() -> Case {
    Case::new("a", Level::Workspace("W".into()), limit()).read(
        2,
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
        (json!({"limit": 2}), json!({"/limit": "user"})),
    )
}

/// Example 5: every reader of the workspace file overrides the edit, so the
/// plan, made on an install that carries Subconscious's release stamp, has
/// no rows. That is a write whose value nothing proves: never a no-op,
/// never approved.
#[test]
fn plan_example_fully_masked_workspace_write_is_unverified_not_a_noop() {
    let case = workspace_case();
    let edits = [case.set("/limit", json!(8))];
    let masked = Synthetic::for_key(&case.key)
        .fields(json!([]))
        .set("/affected_projects", json!(["A", "B"]))
        .set(
            "/apply_plan/tuple_targets",
            json!([{"module": "a", "project": "A"}, {"module": "a", "project": "B"}]),
        )
        .plan(DIGEST);
    assert!(masked.fields.is_empty());
    assert_eq!(case.admit(&edits, &masked), Verdict::Unverified);

    let reader = |project: Option<&str>| {
        row(
            "a",
            project,
            "/limit",
            (value(json!(4)), "workspace"),
            (value(json!(8)), "workspace"),
        )
    };
    assert_eq!(
        case.admit(&edits, &case.plan(json!([reader(Some("A"))]))),
        Verdict::Admitted,
        "B may keep its own value"
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([reader(Some("Elsewhere"))]))),
        Verdict::Unverified,
        "a project of another workspace sharing the file is outside the check"
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([reader(None)]))),
        Verdict::Mismatch,
        "a workspace file doesn't change the global view"
    );
}

/// The draft keeps its edit after the masked plan is set aside, says it
/// couldn't be verified, discards that plan once, and offers no Approve.
#[test]
fn a_masked_workspace_plan_keeps_the_draft_and_sends_no_approval() {
    let mut case = workspace_case();
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let masked = Synthetic::for_key(&case.key)
        .fields(json!([]))
        .set("/affected_projects", json!(["A", "B"]))
        .plan(DIGEST);
    assert!(
        review
            .receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(masked))
            .is_none()
    );
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_UNVERIFIED));
    assert!(
        review
            .card(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([(DIGEST.into(), HERE)])
    );
    assert_eq!(
        case.state.drafts[&case.key].held().to_vec(),
        vec![case.set("/limit", json!(8))]
    );
    assert_eq!(
        review.available(&case.state, &case.reads, &case.key, HERE),
        Ok(())
    );
}

/// The pinned add of a new map entry that only tightens a limit: its old
/// side is a null value from the default, as Subconscious records an
/// absent side, where the read has no such key. It stays approvable.
#[test]
fn the_pinned_tightening_map_entry_add_is_admitted() {
    let properties = json!({"limits": {
        "type": "object", "x-ck-absent": "loosest",
        "patternProperties": {"^[a-z]+$": {
            "type": "integer", "minimum": 0, "x-ck-bound": "lower_only", "x-ck-required": false
        }}
    }});
    let mut case = Case::new("demo", Level::User, properties).read(
        1,
        (
            json!({"limits": {"team": 20}}),
            json!({"/limits/team": "user"}),
        ),
        (json!({}), json!({})),
    );
    let pinned = Synthetic::tightening_map_entry().plan(DIGEST);
    assert!(pinned.tightening_only);
    assert_eq!(pinned.fields[0].old, Some(Value::Null));
    assert_eq!(
        case.admit(&[case.set("/limits/tools", json!(8))], &pinned),
        Verdict::Admitted
    );
    let (mut review, id) = case.review(&[("/limits/tools", json!(8))]);
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(pinned));
    assert_eq!(
        case.approve(&review).map(|(_, operation)| operation.target),
        Some(DIGEST.to_owned())
    );
}

/// A change at another path is not the edit, even when its values match:
/// the order of one provider's accounts (`/providers/anthropic/accounts/order`)
/// is not the order every provider shares (`/accounts/order`), and a sibling
/// the edit never touched is not part of it.
#[test]
fn a_row_at_another_path_or_a_sibling_is_a_mismatch() {
    let accounts = json!({"type": "object", "properties": {
        "order": {"type": "array", "items": {"type": "string"}}, "other": {"type": "integer"}
    }});
    let properties = json!({
        "accounts": accounts,
        "providers": {"type": "object", "patternProperties": {"^.+$": {
            "type": "object", "properties": {"accounts": accounts}
        }}}
    });
    let both = json!({"order": ["a", "b"], "other": 1});
    let case = Case::new("routing", Level::User, properties).read(
        0,
        (
            json!({"accounts": both, "providers": {"anthropic": {"accounts": both}}}),
            json!({
                "/accounts/order": "user", "/accounts/other": "user",
                "/providers/anthropic/accounts/order": "user",
                "/providers/anthropic/accounts/other": "user"
            }),
        ),
        (json!({}), json!({})),
    );
    let path = "/providers/anthropic/accounts/order";
    let edits = [case.set(path, json!(["b", "a"]))];
    let at = |path: &str| {
        user_row(
            "routing",
            path,
            (json!(["a", "b"]), "user"),
            (json!(["b", "a"]), "user"),
        )
    };
    assert_eq!(
        case.admit(&edits, &case.plan(json!([at(path)]))),
        Verdict::Admitted
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([at("/accounts/order")]))),
        Verdict::Mismatch
    );
    let sibling = user_row(
        "routing",
        "/providers/anthropic/accounts/other",
        (json!(1), "user"),
        (json!(2), "user"),
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([at(path), sibling]))),
        Verdict::Mismatch
    );
}

fn everywhere() -> Case {
    Case::new("a", Level::User, limit()).read(
        0,
        (json!({"limit": 2}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    )
}

fn everywhere_rows() -> Value {
    json!([user_row(
        "a",
        "/limit",
        (json!(2), "user"),
        (json!(8), "user")
    )])
}

/// The write target comes from the plan's published write lists alone:
/// the module's user file for Everywhere, the one workspace or project
/// file for a scoped level. Display hints prove nothing, and a mixed,
/// foreign, extra, adopting or non-edit plan is never this edit.
#[test]
fn only_a_write_of_the_drafts_own_file_is_its_plan() {
    let user = everywhere();
    let edits = [user.set("/limit", json!(8))];
    let with = |plan: Synthetic| plan.fields(everywhere_rows()).plan(DIGEST);
    assert_eq!(
        user.admit(&edits, &with(Synthetic::for_key(&user.key))),
        Verdict::Admitted
    );
    let mut foreign = with(Synthetic::everywhere());
    assert_eq!(user.admit(&edits, &foreign), Verdict::Mismatch);
    foreign.unstamped = true;
    foreign.tightening_only = true;
    assert_eq!(
        user.admit(&edits, &foreign),
        Verdict::Mismatch,
        "neither unstamped nor tightening_only proves a target"
    );
    for plan in [
        Synthetic::for_key(&user.key).set(
            "/apply_plan/edit_plan/write_back",
            json!([{"module_id": "a"}, {"module_id": "a"}]),
        ),
        Synthetic::for_key(&user.key).set(
            "/apply_plan/project_file_approvals",
            json!([{"operation": "write",
                "target": {"module": "a", "layer": "workspace", "workspace_id": "W"}}]),
        ),
        Synthetic::for_key(&user.key).without("/apply_plan/edit_plan"),
    ] {
        assert_eq!(user.admit(&edits, &with(plan)), Verdict::Mismatch);
    }

    let workspace = workspace_case();
    let edits = [workspace.set("/limit", json!(8))];
    let rows = json!([row(
        "a",
        Some("A"),
        "/limit",
        (value(json!(4)), "workspace"),
        (value(json!(8)), "workspace")
    )]);
    let scoped = |plan: Synthetic| plan.fields(rows.clone()).plan(DIGEST);
    assert_eq!(
        workspace.admit(&edits, &scoped(Synthetic::for_key(&workspace.key))),
        Verdict::Admitted
    );
    let file = "/apply_plan/project_file_approvals/0";
    let mut entry = Synthetic::for_key(&workspace.key);
    let pinned = entry.at(&format!("/view/plan/changeset{file}")).clone();
    for (member, changed) in [
        ("/target/workspace_id", json!("X")),
        ("/target/layer", json!("project")),
        ("/target/module", json!("b")),
        ("/target/project_id", json!("A")),
        ("/operation", json!("adopt")),
    ] {
        let plan = Synthetic::for_key(&workspace.key).set(&format!("{file}{member}"), changed);
        assert_eq!(
            workspace.admit(&edits, &scoped(plan)),
            Verdict::Mismatch,
            "{member}"
        );
    }
    for plan in [
        Synthetic::for_key(&workspace.key).set(
            "/apply_plan/project_file_approvals",
            json!([pinned, pinned]),
        ),
        Synthetic::for_key(&workspace.key).set(
            "/apply_plan/edit_plan/write_back",
            json!([{"module_id": "a"}]),
        ),
        Synthetic::capture(),
    ] {
        assert_eq!(workspace.admit(&edits, &scoped(plan)), Verdict::Mismatch);
    }

    let project = Case::new("a", Level::Project("B".into()), limit()).read(
        0,
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
    );
    let edits = [project.set("/limit", json!(9))];
    let change = |who: Option<&str>| {
        json!([row(
            "a",
            who,
            "/limit",
            (value(json!(4)), "workspace"),
            (value(json!(9)), "project")
        )])
    };
    let own = |who: Option<&str>| Synthetic::for_key(&project.key).fields(change(who));
    assert_eq!(
        project.admit(&edits, &own(Some("B")).plan(DIGEST)),
        Verdict::Admitted
    );
    assert_eq!(
        project.admit(
            &edits,
            &own(Some("B"))
                .set(&format!("{file}/target/project_id"), json!("A"))
                .plan(DIGEST)
        ),
        Verdict::Mismatch,
        "another project's file"
    );
    assert_eq!(
        project.admit(&edits, &own(Some("A")).plan(DIGEST)),
        Verdict::Unverified,
        "another project's view is outside the check"
    );
    assert_eq!(
        project.admit(&edits, &own(None).plan(DIGEST)),
        Verdict::Mismatch,
        "a project file doesn't change the global view"
    );
}

/// The read must be the one at the plan's base generation, and a newer
/// read voids the check; the view's base revision is never that
/// generation, and a changed schema closes the card.
#[test]
fn staleness_compares_the_schema_and_generation_not_the_base_revision() {
    let case = everywhere();
    let edits = [case.set("/limit", json!(8))];
    let plan = case.plan(everywhere_rows());
    let evidence = Evidence::of(&case.state, &case.reads, &case.key, &edits).unwrap();
    let older = Request {
        key: &case.key,
        generation: 3,
        edits: &edits,
        media: None,
        evidence: &evidence,
    };
    assert_eq!(
        admit(&older, &plan, &case.state, &case.reads),
        Verdict::Unverified
    );

    let mut newer = everywhere();
    let (mut review, id) = newer.review(&[("/limit", json!(8))]);
    review.receive_plan(&newer.state, &newer.reads, &id, PlanAnswer::Plan(plan));
    assert!(newer.approve(&review).is_some());
    newer.read_again(
        1,
        (json!({"limit": 2}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    assert!(newer.approve(&review).is_none());
    assert!(review.revalidate(&newer.state, &newer.reads));
    assert_eq!(review.set_aside(&newer.key), Some(words::PLAN_BASE_CHANGED));

    let mut schema = everywhere();
    let (mut review, id) = schema.review(&[("/limit", json!(8))]);
    let plan = schema.plan(everywhere_rows());
    review.receive_plan(&schema.state, &schema.reads, &id, PlanAnswer::Plan(plan));
    assert!(schema.approve(&review).is_some());
    if let Some(Ok(held)) = schema.state.schemas.get_mut("a") {
        held.schema_digest = "another".into();
    }
    assert!(schema.approve(&review).is_none());
}

/// Each edit needs its row, once, and two rows for one path can't both be
/// the change.
#[test]
fn a_missing_duplicate_or_contradictory_row_is_never_admitted() {
    let read = (
        json!({"limit": 2, "text": "a"}),
        json!({"/limit": "user", "/text": "user"}),
    );
    let case = Case::new(
        "a",
        Level::User,
        json!({"limit": {"type": "integer"}, "text": {"type": "string"}}),
    )
    .read(0, read.clone(), read);
    let edits = [case.set("/limit", json!(8)), case.set("/text", json!("b"))];
    let limit = |new: i64| user_row("a", "/limit", (json!(2), "user"), (json!(new), "user"));
    let text = user_row("a", "/text", (json!("a"), "user"), (json!("b"), "user"));
    assert_eq!(
        case.admit(&edits, &case.plan(json!([limit(8), text]))),
        Verdict::Admitted
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([limit(8)]))),
        Verdict::Unverified
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([limit(8), limit(8), text]))),
        Verdict::Mismatch
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([limit(8), limit(9), text]))),
        Verdict::Mismatch
    );
}

/// A null side is an absent one only where the read had nothing and the
/// row names the default or no source. A setting that can hold null can't
/// tell the two apart.
#[test]
fn a_null_is_absent_only_where_the_read_had_nothing() {
    let properties = json!({"limit": {"type": "integer"}, "blob": {"x-ck-kind": "json"}});
    let held = Case::new("a", Level::User, properties.clone()).read(
        0,
        (json!({"limit": 4}), json!({"/limit": "user"})),
        (json!({}), json!({})),
    );
    let from = |old: Option<Value>, source: &str| {
        json!([row(
            "a",
            None,
            "/limit",
            (old, source),
            (value(json!(5)), "user")
        )])
    };
    let edits = [held.set("/limit", json!(5))];
    assert_eq!(
        held.admit(&edits, &held.plan(from(Some(Value::Null), "default"))),
        Verdict::Mismatch,
        "a null where the read shows a value"
    );
    assert_eq!(
        held.admit(&edits, &held.plan(from(value(json!(4)), "user"))),
        Verdict::Admitted
    );

    let unset = Case::new("a", Level::User, properties).read(
        0,
        (json!({}), json!({})),
        (json!({}), json!({})),
    );
    let edits = [unset.set("/limit", json!(5))];
    assert_eq!(
        unset.admit(&edits, &unset.plan(from(Some(Value::Null), "default"))),
        Verdict::Admitted
    );
    assert_eq!(
        unset.admit(&edits, &unset.plan(from(Some(Value::Null), "user"))),
        Verdict::Mismatch
    );
    assert_eq!(
        unset.admit(&edits, &unset.plan(from(value(json!(4)), "user"))),
        Verdict::Mismatch
    );
    let edits = [unset.set("/blob", json!({"a": 1}))];
    let opaque = unset.plan(json!([row(
        "a",
        None,
        "/blob",
        (Some(Value::Null), "default"),
        (value(json!({"a": 1})), "user")
    )]));
    assert_eq!(unset.admit(&edits, &opaque), Verdict::Unverified);
}

/// A side that isn't a value (a secret's digest, or a kind this app
/// doesn't know) proves no change and no reset.
#[test]
fn a_non_value_kind_never_proves_a_change() {
    let case = everywhere();
    let edits = [case.set("/limit", json!(8))];
    for (side, kind) in [
        (
            "old",
            json!({"kind": "redacted", "digest": "sha256:secret"}),
        ),
        ("new", json!({"kind": "a_later_kind"})),
    ] {
        let mut rows = everywhere_rows();
        rows[0][side] = kind;
        assert_eq!(
            case.admit(&edits, &case.plan(rows)),
            Verdict::Unverified,
            "{side}"
        );
    }
}

/// A refused plan without its write lists keeps the refusal on its card;
/// rows that aren't the edit set it aside all the same.
#[test]
fn a_refused_plan_keeps_its_refusal_and_a_mismatch_still_wins() {
    let mut case = Case::new("a", Level::Project("A".into()), limit()).read(
        0,
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
    );
    let edits = [case.set("/limit", json!(9))];
    let refused = Synthetic::refused_project().plan(DIGEST);
    assert!(!refused.can_apply());
    assert_eq!(case.admit(&edits, &refused), Verdict::Refused);
    let wrong = || {
        Synthetic::refused_project()
            .fields(json!([row(
                "a",
                Some("A"),
                "/other",
                (value(json!(1)), "project"),
                (value(json!(2)), "project")
            )]))
            .plan(DIGEST)
    };
    assert_eq!(case.admit(&edits, &wrong()), Verdict::Mismatch);

    let (mut review, id) = case.review(&[("/limit", json!(9))]);
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(refused));
    let card = review
        .card(&case.state, &case.reads, &case.key, HERE)
        .unwrap();
    assert!(!card.refusals.is_empty());
    assert!(card.approve.is_none());
    review.close();
    review.take_discards();
    let id = review
        .begin(&case.state, &case.reads, &case.key, HERE)
        .unwrap()
        .id;
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(wrong()));
    assert!(
        review
            .card(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
}

/// A map entry the edit creates shows its member's own row and one for
/// each default its schema declares, and nothing more.
#[test]
fn a_created_map_entry_brings_exactly_its_schema_defaults() {
    let properties = json!({"models": {"type": "object", "additionalProperties": {
        "type": "object",
        "properties": {"x": {"type": "integer"}, "y": {"type": "integer", "default": 3}}
    }}});
    let case = Case::new("a", Level::User, properties).read(
        0,
        (
            json!({"models": {"bar": {"x": 1, "y": 3}}}),
            json!({"/models/bar/x": "user", "/models/bar/y": "default"}),
        ),
        (json!({}), json!({})),
    );
    let edits = [case.set("/models/foo", json!({"x": 2}))];
    let member = |path: &str, new: Value, source: &str| {
        row(
            "a",
            None,
            path,
            (Some(Value::Null), "default"),
            (value(new), source),
        )
    };
    let x = member("/models/foo/x", json!(2), "user");
    let y = member("/models/foo/y", json!(3), "default");
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x, y]))),
        Verdict::Admitted
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x]))),
        Verdict::Unverified
    );
    let mine = member("/models/foo/y", json!(3), "user");
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x, mine]))),
        Verdict::Mismatch
    );
    let extra = member("/models/foo/z", json!(1), "default");
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x, y, extra]))),
        Verdict::Mismatch
    );
}

/// Edits that ask the level for what it already holds change nothing.
#[test]
fn edits_the_level_already_holds_change_nothing() {
    let case = everywhere();
    let edits = [case.set("/limit", json!(2))];
    assert_eq!(
        case.admit(&edits, &case.plan(json!([]))),
        Verdict::NothingChanges
    );
    assert_eq!(
        Verdict::NothingChanges.notice(),
        Some(words::NOTHING_WOULD_CHANGE)
    );
}

/// A plan that isn't the edit is discarded once, by digest, and set aside
/// with its sentence; the draft stays, and changing it clears the
/// sentence.
#[test]
fn a_mismatched_plan_is_discarded_and_the_draft_kept() {
    let mut case = everywhere();
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let wrong = case.plan(json!([user_row(
        "a",
        "/limit",
        (json!(2), "user"),
        (json!(9), "user")
    )]));
    assert!(
        review
            .receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(wrong))
            .is_none()
    );
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
    assert_eq!(
        words::PLAN_MISMATCH,
        "The proposed changes don\u{2019}t match your edits. Review them again."
    );
    assert!(
        review
            .card(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
    assert!(
        review
            .open_plan(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([(DIGEST.into(), HERE)])
    );
    assert_eq!(
        case.state.drafts[&case.key].held().to_vec(),
        vec![case.set("/limit", json!(8))]
    );
    assert_eq!(
        review.available(&case.state, &case.reads, &case.key, HERE),
        Ok(())
    );
    review.draft_changed(&case.key);
    assert_eq!(review.set_aside(&case.key), None);
}

/// After the card opens, at generation 0 and with the draft unchanged, a
/// new value or source for the setting voids the check: the card, the
/// open plan and a cached press all come to nothing, and the plan is set
/// aside once its read is in.
#[test]
fn a_changed_value_or_source_after_admission_voids_it() {
    let above = (json!({"limit": 1}), json!({"/limit": "default"}));
    for changed in [
        (json!({"limit": 3}), json!({"/limit": "user"})),
        (json!({"limit": 2}), json!({"/limit": "default"})),
    ] {
        let mut case = everywhere();
        let (mut review, id) = case.review(&[("/limit", json!(8))]);
        let plan = case.plan(everywhere_rows());
        review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
        let pressed = case.approve(&review).expect("the plan is admitted");
        case.read_again(0, changed, above.clone());
        assert!(
            review
                .card(&case.state, &case.reads, &case.key, HERE)
                .is_none()
        );
        assert!(
            review
                .open_plan(&case.state, &case.reads, &case.key, HERE)
                .is_none()
        );
        assert!(
            review
                .apply_sent(&case.state, &case.reads, &pressed.0, &pressed.1)
                .is_none(),
            "a cached press sends nothing"
        );
        assert!(review.revalidate(&case.state, &case.reads));
        assert_eq!(review.set_aside(&case.key), Some(words::PLAN_BASE_CHANGED));
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([(DIGEST.into(), HERE)])
        );
        assert_eq!(
            review.available(&case.state, &case.reads, &case.key, HERE),
            Ok(())
        );
    }
}

/// A change that lands while the plan is being made sets the plan aside
/// when it arrives.
#[test]
fn a_change_while_the_plan_is_made_sets_it_aside() {
    let mut case = everywhere();
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    case.read_again(
        0,
        (json!({"limit": 3}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    let plan = case.plan(everywhere_rows());
    assert!(
        review
            .receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan))
            .is_none()
    );
    assert!(
        review
            .card(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_BASE_CHANGED));
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([(DIGEST.into(), HERE)])
    );
}

/// While the setting is read again the plan can't be approved; when the
/// read brings the same values, the card is back.
#[test]
fn a_read_in_flight_hides_the_plan_until_it_answers() {
    let mut case = everywhere();
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let plan = case.plan(everywhere_rows());
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
    let read = case
        .reads
        .begin(case.key.clone(), None, &test_data::registry(), 1)
        .unwrap();
    assert!(case.approve(&review).is_none());
    assert!(!review.revalidate(&case.state, &case.reads));
    case.answer(
        &read,
        0,
        (json!({"limit": 2}), json!({"/limit": "user"})),
        (json!({"limit": 1}), json!({"/limit": "default"})),
    );
    assert!(case.approve(&review).is_some());
}

fn watching(projects: &[&str]) -> Modules {
    Modules {
        stamped: true,
        modules: Vec::new(),
        projects: projects
            .iter()
            .map(|project| {
                serde_json::from_value::<ModuleRow>(json!({
                    "module_id": "a", "gated": true, "status": "adopted",
                    "project_id": project, "workspace_id": "W"
                }))
                .unwrap()
            })
            .collect(),
    }
}

/// A registry listing with another membership, or a settings watch that
/// no longer lists a project the plan names, voids the check; the same
/// listing read again does not.
#[test]
fn a_new_membership_or_a_dropped_project_voids_admission() {
    let rows = || {
        let mut rows = everywhere_rows();
        rows.as_array_mut().unwrap().push(row(
            "a",
            Some("B"),
            "/limit",
            (value(json!(2)), "user"),
            (value(json!(8)), "user"),
        ));
        rows
    };
    let open = |case: &mut Case| {
        let (mut review, id) = case.review(&[("/limit", json!(8))]);
        let plan = case.plan(rows());
        review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
        assert!(case.approve(&review).is_some());
        review
    };

    let mut same = everywhere();
    let review = open(&mut same);
    same.reads.listed(&test_data::registry(), 2);
    assert!(same.approve(&review).is_some());

    let mut moved = everywhere();
    let mut review = open(&mut moved);
    let mut registry = test_data::registry();
    let b = registry
        .iter_mut()
        .find(|project| project.id() == Some("B"))
        .unwrap();
    b.workspace_id = Some("X".into());
    moved.reads.listed(&registry, 2);
    assert!(moved.approve(&review).is_none());
    assert!(review.revalidate(&moved.state, &moved.reads));
    assert_eq!(review.set_aside(&moved.key), Some(words::PLAN_BASE_CHANGED));

    let mut dropped = everywhere();
    dropped.state.modules = Some(Ok(watching(&["A", "B"])));
    let review = open(&mut dropped);
    dropped.state.modules = Some(Ok(watching(&["A"])));
    assert!(dropped.approve(&review).is_none());
}

/// The Spending Tracker's settings read with the overall limits at $10 a
/// day and $30 a month in the person's own settings, for the draft `part`:
/// Budgets' limits, or the module's own page.
fn budget_case_for(part: DraftPart) -> Case {
    budget_case_reading(
        part,
        (
            json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 30}}}),
            json!({
                "/spend_limits/overall/day_usd": "user",
                "/spend_limits/overall/month_usd": "user"
            }),
        ),
        (json!({}), json!({})),
    )
}

/// The Spending Tracker's settings for the draft `part`, read as `shown`
/// and `above` say.
fn budget_case_reading(part: DraftPart, shown: (Value, Value), above: (Value, Value)) -> Case {
    let key = DraftKey::new("astrocyte", Level::User).with_part(part);
    let limit = json!({"type": "object", "properties": {
        "day_usd": {"type": "number"}, "month_usd": {"type": "number"}
    }});
    Case::keyed(
        key,
        json!({"spend_limits": {"type": "object", "properties": {
            "overall": limit,
            "at_limit": {"type": "string", "enum": ["refuse", "card"]},
            "refresh": {"type": "integer"}
        }}}),
    )
    .read(0, shown, above)
}

/// Budgets' draft of the limits, read as [`budget_case_for`] reads it.
fn budget_case() -> Case {
    budget_case_for(DraftPart::SpendLimits)
}

const OVERALL_LIMITS: &str = "/spend_limits/overall";
const OVERALL_DAY: &str = "/spend_limits/overall/day_usd";
const OVERALL_MONTH: &str = "/spend_limits/overall/month_usd";

#[test]
fn a_budget_object_can_change_periods_but_no_other_members() {
    let key = DraftKey::new("astrocyte", Level::User).with_part(DraftPart::SpendLimits);
    let mut case = Case::keyed(key, json!({"spend_limits":{"type":"object","properties":{
        "overall":{"type":"object","properties":{"day_usd":{"type":"number"},"note":{"type":"string"}}}
    }}})).read(0, (
        json!({"spend_limits":{"overall":{"day_usd":10,"note":"saved"}}}),
        json!({"/spend_limits/overall/day_usd":"user","/spend_limits/overall/note":"user"}),
    ), (json!({}), json!({})));
    for (action, allowed) in [
        (EditAction::Set(json!({"day_usd":12,"note":"saved"})), true),
        (
            EditAction::Set(json!({"day_usd":12,"note":"changed"})),
            false,
        ),
        (EditAction::Set(json!({"day_usd":12})), false),
        (EditAction::Remove, false),
    ] {
        assert!(
            case.state
                .draft_forms(&case.key)
                .unwrap()
                .stage(OVERALL_LIMITS, action.clone())
        );
        let mut review = LevelReview::default();
        assert_eq!(
            review
                .begin(&case.state, &case.reads, &case.key, HERE)
                .is_ok(),
            allowed,
            "{action:?}"
        );
    }
}

/// Whether Budgets' draft holding `action` at `path` can begin its review,
/// in `case`.
fn budget_begins(case: &mut Case, path: &str, action: EditAction) -> bool {
    case.state.drafts.remove(&case.key);
    case.state
        .draft_forms(&case.key)
        .unwrap()
        .stage(path, action);
    let mut review = LevelReview::default();
    review
        .begin(&case.state, &case.reads, &case.key, HERE)
        .is_ok()
}

/// A limit's object is refused before a plan is asked for when a period is
/// not an exact amount, when it carries a member the saved object doesn't,
/// or when it empties a period the levels above also set; a rule is
/// refused once the declared schema no longer takes both its choices.
#[test]
fn a_budget_object_needs_exact_amounts_and_no_new_member_and_a_rule_its_schema() {
    let mut case = budget_case();
    let day = |value: Value| EditAction::Set(json!({"day_usd": value, "month_usd": 30}));
    assert!(budget_begins(&mut case, OVERALL_LIMITS, day(json!(12))));
    assert!(budget_begins(&mut case, OVERALL_LIMITS, day(json!(12.5))));
    for amount in [json!(-1), json!(12.009), json!("12")] {
        assert!(
            !budget_begins(&mut case, OVERALL_LIMITS, day(amount.clone())),
            "{amount}"
        );
    }
    // A member the saved object doesn't hold.
    let extra = EditAction::Set(json!({"day_usd": 12, "month_usd": 30, "refresh": 1}));
    assert!(!budget_begins(&mut case, OVERALL_LIMITS, extra));
    // Taking out a row that holds only its periods is a removal of both.
    // (The sample read lists no layers, so the draft can't hold it; the
    // check itself is asked.)
    let pair = case.reads.pair(&case.state, &case.key).unwrap();
    let schema = case.state.schemas[&case.key.module_id].as_ref().unwrap();
    assert!(budget_edit_fits(pair, schema, &case.remove(OVERALL_LIMITS)));
    // A period the levels above also set can't be emptied by the user
    // settings: taking it out of the object, or the object out, would
    // leave theirs in force.
    let mut inherited = budget_case_reading(
        DraftPart::SpendLimits,
        (
            json!({"spend_limits": {"overall": {"day_usd": 10, "month_usd": 40}}}),
            json!({
                "/spend_limits/overall/day_usd": "user",
                "/spend_limits/overall/month_usd": "user"
            }),
        ),
        (
            json!({"spend_limits": {"overall": {"month_usd": 50}}}),
            json!({"/spend_limits/overall/month_usd": "default"}),
        ),
    );
    assert!(budget_begins(
        &mut inherited,
        OVERALL_LIMITS,
        EditAction::Set(json!({"day_usd": 12, "month_usd": 40}))
    ));
    assert!(!budget_begins(
        &mut inherited,
        OVERALL_LIMITS,
        EditAction::Set(json!({"day_usd": 12}))
    ));
    let pair = inherited
        .reads
        .pair(&inherited.state, &inherited.key)
        .unwrap();
    let schema = inherited.state.schemas[&inherited.key.module_id]
        .as_ref()
        .unwrap();
    assert!(!budget_edit_fits(
        pair,
        schema,
        &inherited.remove(OVERALL_LIMITS)
    ));
    // The rule's choice, while the declared schema takes both choices, and
    // not once it takes only one.
    let card = EditAction::Set(json!("card"));
    assert!(budget_begins(
        &mut case,
        "/spend_limits/at_limit",
        card.clone()
    ));
    let mut narrow = Case::keyed(
        case.key.clone(),
        json!({"spend_limits": {"type": "object", "properties": {
            "overall": {"type": "object"},
            "at_limit": {"type": "string", "enum": ["card"]}
        }}}),
    )
    .read(0, (json!({}), json!({})), (json!({}), json!({})));
    assert!(!budget_begins(&mut narrow, "/spend_limits/at_limit", card));
}

/// The budget limits' plans pass the same check as any module's: a day and
/// month change needs a row for each period, and a plan that shows only
/// one of them, only the object holding them, or another setting entirely
/// is never approved.
#[test]
fn budget_limits_pass_the_module_check_with_a_row_for_every_changed_period() {
    let case = budget_case();
    let edits = [case.set(OVERALL_LIMITS, json!({"day_usd": 20, "month_usd": 40}))];
    let day = user_row(
        "astrocyte",
        OVERALL_DAY,
        (json!(10), "user"),
        (json!(20), "user"),
    );
    let month = user_row(
        "astrocyte",
        OVERALL_MONTH,
        (json!(30), "user"),
        (json!(40), "user"),
    );
    let both = case.plan(json!([day.clone(), month]));
    assert_eq!(case.admit(&edits, &both), Verdict::Admitted);
    let day_only = case.plan(json!([day]));
    assert_eq!(case.admit(&edits, &day_only), Verdict::Unverified);
    let parent_only = case.plan(json!([user_row(
        "astrocyte",
        OVERALL_LIMITS,
        (json!({"day_usd": 10, "month_usd": 30}), "user"),
        (json!({"day_usd": 20, "month_usd": 40}), "user")
    )]));
    assert!(!case.admit(&edits, &parent_only).shows());
    let unrelated = Synthetic::everywhere().plan(DIGEST);
    assert_eq!(case.admit(&edits, &unrelated), Verdict::Mismatch);
}

/// Budgets' draft writes a limit's whole object or a rule's offered choice,
/// nothing else, even inside `/spend_limits`; the Spending Tracker's own
/// page never writes there. Any other edit is refused before a plan is
/// asked for, and says why.
#[test]
fn budget_limits_write_only_a_limits_object_or_a_rule_choice() {
    let case = budget_case();
    let day = user_row(
        "astrocyte",
        OVERALL_DAY,
        (json!(10), "user"),
        (json!(20), "user"),
    );
    let plan = case.plan(json!([day]));
    for edit in [
        case.set(OVERALL_DAY, json!(20)),
        case.set("/spend_limits/refresh", json!(5)),
        case.set("/spend_limits/at_limit", json!("later")),
        case.set(OVERALL_LIMITS, json!(20)),
    ] {
        assert_eq!(
            case.admit(std::slice::from_ref(&edit), &plan),
            Verdict::Mismatch,
            "{}",
            edit.path
        );
    }
    let mut leaf = budget_case();
    let mut review = LevelReview::default();
    let mut forms = leaf.state.draft_forms(&leaf.key).unwrap();
    assert!(!forms.stage(OVERALL_DAY, EditAction::Set(json!(20))));
    assert!(forms.draft().held().is_empty());
    // Review must still reject an edit that did not come through form staging.
    let forged = leaf.set(OVERALL_DAY, json!(20));
    leaf.state
        .drafts
        .get_mut(&leaf.key)
        .unwrap()
        .held_mut()
        .push(forged);
    assert!(
        review
            .begin(&leaf.state, &leaf.reads, &leaf.key, HERE)
            .is_err()
    );
    assert_eq!(review.set_aside(&leaf.key), Some(words::PLAN_MISMATCH));
    // The same object or rule choice is a budget edit.
    let (_, id) =
        budget_case().review(&[(OVERALL_LIMITS, json!({"day_usd": 20, "month_usd": 30}))]);
    assert_eq!(id.key, leaf.key);
    let (review, _) = budget_case().review(&[("/spend_limits/at_limit", json!("card"))]);
    assert!(review.unsent().is_some());
    let module = budget_case_for(DraftPart::Module);
    let module_edit = module.set(OVERALL_LIMITS, json!({"day_usd": 20}));
    assert_eq!(
        module.admit(&[module_edit], &plan),
        Verdict::Mismatch,
        "the module's own page never writes a limit"
    );
}

/// A map of entries with two members, as a workspace may hold it, with a
/// default for `y` when one is given.
fn models_case(y_default: Option<i64>) -> Case {
    let mut y = json!({"type": "integer"});
    if let Some(default) = y_default {
        y["default"] = json!(default);
    }
    let properties = json!({"models": {"type": "object", "patternProperties": {"^[a-z]+$": {
        "type": "object", "properties": {"x": {"type": "integer"}, "y": y}
    }}}});
    Case::new("a", Level::Workspace("W".into()), properties).read(
        2,
        (
            json!({"models": {"bar": {"x": 1}}}),
            json!({"/models/bar/x": "workspace"}),
        ),
        (json!({}), json!({})),
    )
}

/// A row for `project` of a member a new entry gains.
fn member_row(project: &str, path: &str, new: i64, source: &str) -> Value {
    row(
        "a",
        Some(project),
        path,
        (Some(Value::Null), "default"),
        (value(json!(new)), source),
    )
}

/// Each reader may hide some of a workspace edit's leaves behind its own
/// settings, so the leaves may show in different readers. A leaf the edit
/// sets that no reader shows is not proven by a sibling's row: no Approve,
/// the plan is discarded, and the draft stays.
#[test]
fn every_leaf_a_workspace_edit_sets_needs_some_reader_showing_it() {
    let mut case = models_case(None);
    let value_set = json!({"x": 2, "y": 7});
    let edits = [case.set("/models/foo", value_set.clone())];
    let x = member_row("A", "/models/foo/x", 2, "workspace");
    let y = member_row("B", "/models/foo/y", 7, "workspace");
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x.clone(), y]))),
        Verdict::Admitted,
        "A shows x and B shows y"
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x.clone()]))),
        Verdict::Unverified,
        "no reader shows y"
    );

    let (mut review, id) = case.review(&[("/models/foo", value_set)]);
    let only_x = case.plan(json!([x]));
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(only_x));
    assert!(case.approve(&review).is_none());
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_UNVERIFIED));
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([(DIGEST.into(), HERE)])
    );
    assert_eq!(case.state.drafts[&case.key].held().to_vec(), edits.to_vec());
}

/// A default the new entry takes is not the value the person set: it can't
/// stand in for the edited member's row, which needs no default beside it.
#[test]
fn a_new_entrys_default_never_stands_in_for_the_edited_member() {
    let case = models_case(Some(3));
    let edits = [case.set("/models/foo/x", json!(2))];
    let x = member_row("A", "/models/foo/x", 2, "workspace");
    let y = member_row("A", "/models/foo/y", 3, "default");
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x.clone(), y.clone()]))),
        Verdict::Admitted
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([x]))),
        Verdict::Admitted
    );
    assert_eq!(
        case.admit(&edits, &case.plan(json!([y]))),
        Verdict::Unverified,
        "only the default shows"
    );
}

/// A reset to the level above and a value the level above already gives,
/// now held by the workspace, are changes too: each needs a reader that
/// shows it, never nothing.
#[test]
fn a_workspace_reset_or_source_change_needs_a_reader_showing_it() {
    let reset = workspace_case();
    let edits = [reset.remove("/limit")];
    let back = json!([row(
        "a",
        Some("A"),
        "/limit",
        (value(json!(4)), "workspace"),
        (value(json!(2)), "user")
    )]);
    assert_eq!(reset.admit(&edits, &reset.plan(back)), Verdict::Admitted);
    assert_eq!(
        reset.admit(&edits, &reset.plan(json!([]))),
        Verdict::Unverified
    );

    let read = (json!({"limit": 2}), json!({"/limit": "user"}));
    let source = Case::new("a", Level::Workspace("W".into()), limit()).read(2, read.clone(), read);
    let edits = [source.set("/limit", json!(2))];
    let held = json!([row(
        "a",
        Some("B"),
        "/limit",
        (value(json!(2)), "user"),
        (value(json!(2)), "workspace")
    )]);
    assert_eq!(source.admit(&edits, &source.plan(held)), Verdict::Admitted);
    assert_eq!(
        source.admit(&edits, &source.plan(json!([]))),
        Verdict::Unverified
    );
}

/// A read that lands after the review began is compared only where the
/// rows were predicted from: another setting's new value leaves the check
/// standing, and an object around the edit that gains a member voids it.
#[test]
fn a_new_read_is_compared_only_where_the_rows_come_from() {
    let mut case = Case::new("demo", Level::User, rules()).read(
        0,
        (
            json!({"rules": {"k": {}}, "other": 1}),
            json!({"/other": "user"}),
        ),
        (json!({}), json!({})),
    );
    let edits = [case.set("/rules/k/hosts", json!(["x"]))];
    let plan = case.plan(json!([
        row(
            "demo",
            None,
            "/rules/k",
            (value(json!({})), "default"),
            (value(json!({"hosts": ["x"]})), "user")
        ),
        row(
            "demo",
            None,
            "/rules/k/hosts",
            (Some(Value::Null), "default"),
            (value(json!(["x"])), "user")
        )
    ]));
    let evidence = Evidence::of(&case.state, &case.reads, &case.key, &edits).unwrap();
    let key = case.key.clone();
    let request = Request {
        key: &key,
        generation: 0,
        edits: &edits,
        media: None,
        evidence: &evidence,
    };
    assert_eq!(
        admit(&request, &plan, &case.state, &case.reads),
        Verdict::Admitted
    );
    case.read_again(
        0,
        (
            json!({"rules": {"k": {}}, "other": 2}),
            json!({"/other": "user"}),
        ),
        (json!({}), json!({})),
    );
    assert_eq!(
        admit(&request, &plan, &case.state, &case.reads),
        Verdict::Admitted
    );
    case.read_again(
        0,
        (
            json!({"rules": {"k": {"note": "n"}}, "other": 2}),
            json!({"/other": "user", "/rules/k/note": "user"}),
        ),
        (json!({}), json!({})),
    );
    assert_eq!(
        admit(&request, &plan, &case.state, &case.reads),
        Verdict::Changed
    );
}

/// The workspace edit of Subconscious's worked example 5 (every reader
/// overrides it), opened as a review: `/limit` 4 from the
/// workspace over 2 from the person's settings, set to 8, with project A's
/// row showing it.
fn open_workspace_review() -> (Case, LevelReview, (PlanId, Operation)) {
    let mut case = workspace_case();
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let plan = case.plan(json!([row(
        "a",
        Some("A"),
        "/limit",
        (value(json!(4)), "workspace"),
        (value(json!(8)), "workspace")
    )]));
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
    let pressed = case.approve(&review).expect("the plan is admitted");
    (case, review, pressed)
}

/// The level above changes at the same generation, in value or only in
/// source: the open plan's Approve goes at once, the plan is set aside for
/// good, and a later read bringing the old settings back doesn't restore it.
#[test]
fn a_change_in_the_level_above_voids_the_review_for_good() {
    let shown = || (json!({"limit": 4}), json!({"/limit": "workspace"}));
    for above in [
        (json!({"limit": 3}), json!({"/limit": "user"})),
        (json!({"limit": 2}), json!({"/limit": "default"})),
    ] {
        let (mut case, mut review, pressed) = open_workspace_review();
        let read = case.read_again(2, shown(), above);
        assert!(case.approve(&review).is_none());
        assert!(review.read_answered(&case.state, &case.reads, &read));
        assert_eq!(review.set_aside(&case.key), Some(words::PLAN_BASE_CHANGED));
        assert_eq!(
            review.take_discards(),
            BTreeMap::from([(DIGEST.into(), HERE)])
        );
        case.read_again(2, shown(), (json!({"limit": 2}), json!({"/limit": "user"})));
        assert!(case.approve(&review).is_none());
        assert!(
            review
                .apply_sent(&case.state, &case.reads, &pressed.0, &pressed.1)
                .is_none()
        );
    }
}

/// The same while the plan is being made: the reply that comes after the
/// settings went back is still set aside.
#[test]
fn a_change_and_return_while_the_plan_is_made_sets_its_reply_aside() {
    let mut case = workspace_case();
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let shown = || (json!({"limit": 4}), json!({"/limit": "workspace"}));
    let changed = case.read_again(2, shown(), (json!({"limit": 3}), json!({"/limit": "user"})));
    assert!(!review.read_answered(&case.state, &case.reads, &changed));
    case.read_again(2, shown(), (json!({"limit": 2}), json!({"/limit": "user"})));
    let plan = case.plan(json!([row(
        "a",
        Some("A"),
        "/limit",
        (value(json!(4)), "workspace"),
        (value(json!(8)), "workspace")
    )]));
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
    assert!(case.approve(&review).is_none());
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_BASE_CHANGED));
}

/// A module's own watch row announcing another generation or schema takes
/// the Approve away before any read of it starts.
#[test]
fn a_watch_announcing_a_new_generation_or_schema_voids_the_review_at_once() {
    let announced = |generation: u64, digest: &str| {
        decode_modules(
            &serde_json::to_vec(&json!({"stamped": true, "modules": [{
                "module_id": "a", "gated": true, "status": "adopted",
                "approved_generation": generation, "schema_digest": digest
            }]}))
            .unwrap(),
        )
        .unwrap()
    };
    for later in [announced(3, "digest"), announced(2, "another")] {
        let mut case = workspace_case();
        case.state.modules = Some(Ok(announced(2, "digest")));
        let (mut review, id) = case.review(&[("/limit", json!(8))]);
        let plan = case.plan(json!([row(
            "a",
            Some("A"),
            "/limit",
            (value(json!(4)), "workspace"),
            (value(json!(8)), "workspace")
        )]));
        review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
        assert!(case.approve(&review).is_some());
        case.state.modules = Some(Ok(later));
        assert!(case.approve(&review).is_none());
        assert!(review.revalidate(&case.state, &case.reads));
        assert_eq!(review.set_aside(&case.key), Some(words::PLAN_BASE_CHANGED));
    }
}

/// An answer older than the settings already held is still turned away,
/// and the open review is set aside instead of waiting on it.
#[test]
fn an_older_answer_sets_the_review_aside_instead_of_leaving_it_waiting() {
    let (mut case, mut review, _) = open_workspace_review();
    let read = case.again();
    let older = case.reply(
        &read,
        1,
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
        (json!({"limit": 2}), json!({"/limit": "user"})),
    );
    assert_eq!(older, [false, false], "an older answer is not taken");
    assert!(review.read_answered(&case.state, &case.reads, &read));
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_BASE_CHANGED));
    assert!(
        review
            .open_plan(&case.state, &case.reads, &case.key, HERE)
            .is_none()
    );
}

/// A project's own read, at the plan's generation, is evidence for that
/// project: a row it contradicts is not the change, while leaving that
/// project out is fine. A read at another generation says nothing.
#[test]
fn a_project_row_its_own_read_contradicts_is_a_mismatch() {
    for (generation, verdict) in [(0, Verdict::Mismatch), (1, Verdict::Admitted)] {
        let mut case = everywhere();
        let project = DraftKey::new("a", Level::Project("A".into()));
        let read = case
            .reads
            .begin(project, None, &test_data::registry(), 1)
            .unwrap();
        let held = (json!({"limit": 9}), json!({"/limit": "project"}));
        case.reply(&read, generation, held.clone(), held);
        let edits = [case.set("/limit", json!(8))];
        let global = user_row("a", "/limit", (json!(2), "user"), (json!(8), "user"));
        let project_a = row(
            "a",
            Some("A"),
            "/limit",
            (value(json!(2)), "user"),
            (value(json!(8)), "user"),
        );
        assert_eq!(
            case.admit(&edits, &case.plan(json!([global.clone(), project_a]))),
            verdict,
            "A's read at generation {generation}"
        );
        assert_eq!(
            case.admit(&edits, &case.plan(json!([global]))),
            Verdict::Admitted
        );
    }
}

/// When the registry and the module's settings watch disagree about a
/// project the level reaches (other workspaces, or a project the watch
/// has and a successful listing doesn't), no plan of that review can be
/// approved, even one that leaves the project out. A project the watch
/// doesn't list is no disagreement.
#[test]
fn registry_and_watch_disagreeing_about_a_reached_project_refuse_every_plan() {
    let watch = |rows: &[(&str, &str)]| Modules {
        stamped: true,
        modules: Vec::new(),
        projects: rows
            .iter()
            .map(|(project, workspace)| {
                serde_json::from_value::<ModuleRow>(json!({
                    "module_id": "a", "gated": true, "status": "adopted",
                    "project_id": project, "workspace_id": workspace
                }))
                .unwrap()
            })
            .collect(),
    };
    let b_only = json!([row(
        "a",
        Some("B"),
        "/limit",
        (value(json!(4)), "workspace"),
        (value(json!(8)), "workspace")
    )]);
    for (rows, verdict) in [
        (vec![("A", "X")], Verdict::Unverified),
        (vec![("Gone", "W")], Verdict::Unverified),
        (vec![("A", "W")], Verdict::Admitted),
        (vec![], Verdict::Admitted),
    ] {
        let mut case = workspace_case();
        case.state.modules = Some(Ok(watch(&rows)));
        let edits = [case.set("/limit", json!(8))];
        assert_eq!(
            case.admit(&edits, &case.plan(b_only.clone())),
            verdict,
            "{rows:?}"
        );
    }
    let mut project = Case::new("a", Level::Project("B".into()), limit()).read(
        0,
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
        (json!({"limit": 4}), json!({"/limit": "workspace"})),
    );
    project.state.modules = Some(Ok(watch(&[("A", "X")])));
    let edits = [project.set("/limit", json!(9))];
    let own = json!([row(
        "a",
        Some("B"),
        "/limit",
        (value(json!(4)), "workspace"),
        (value(json!(9)), "project")
    )]);
    assert_eq!(
        project.admit(&edits, &project.plan(own)),
        Verdict::Admitted,
        "A is not a project B's edit reaches"
    );
}

/// An Everywhere review pressed before the registry's first listing came
/// takes it as it arrives, in either order; if the listing fails, the plan
/// is set aside rather than left waiting.
#[test]
fn an_everywhere_review_before_the_first_registry_listing_takes_it_in_either_order() {
    let unlisted = || {
        let mut case = Case::listed(DraftKey::new("a", Level::User), limit(), &[], 0).read(
            0,
            (json!({"limit": 2}), json!({"/limit": "user"})),
            (json!({"limit": 1}), json!({"/limit": "default"})),
        );
        case.reads.registry_asked();
        let (review, id) = case.review(&[("/limit", json!(8))]);
        (case, review, id)
    };
    let plan = |case: &Case| {
        let mut rows = everywhere_rows();
        rows.as_array_mut().unwrap().push(row(
            "a",
            Some("B"),
            "/limit",
            (value(json!(2)), "user"),
            (value(json!(8)), "user"),
        ));
        case.plan(rows)
    };

    let (mut case, mut review, id) = unlisted();
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan(&case)));
    assert!(case.approve(&review).is_none(), "waiting for the registry");
    assert!(!review.revalidate(&case.state, &case.reads));
    case.reads.listed(&test_data::registry(), 1);
    assert!(case.approve(&review).is_some());

    let (mut case, mut review, id) = unlisted();
    case.reads.listed(&test_data::registry(), 1);
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan(&case)));
    assert!(case.approve(&review).is_some());

    let (mut case, mut review, id) = unlisted();
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan(&case)));
    case.reads.registry_failed();
    assert!(case.approve(&review).is_none());
    assert!(review.revalidate(&case.state, &case.reads));
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_UNVERIFIED));

    let (case, mut review, id) = unlisted();
    let global = case.plan(everywhere_rows());
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(global));
    assert!(
        case.approve(&review).is_some(),
        "a plan naming no project needs no registry"
    );
}

/// Subconscious's worked example 2 (an empty object's first child), set as
/// the whole entry: the same two rows. The object's own
/// row compares its values, and each of its sources must be one the
/// global view has.
#[test]
fn the_first_child_set_as_the_whole_entry_gives_the_same_rows() {
    let case = Case::new("demo", Level::User, rules()).read(
        0,
        (json!({"rules": {"k": {}}}), json!({"/rules/k": "user"})),
        (json!({}), json!({})),
    );
    let edits = [case.set("/rules/k", json!({"hosts": ["x"]}))];
    let rows = |new_source: &str| {
        json!([
            row(
                "demo",
                None,
                "/rules/k",
                (value(json!({})), "default"),
                (value(json!({"hosts": ["x"]})), new_source)
            ),
            row(
                "demo",
                None,
                "/rules/k/hosts",
                (Some(Value::Null), "default"),
                (value(json!(["x"])), "user")
            )
        ])
    };
    assert_eq!(
        case.admit(&edits, &case.plan(rows("user"))),
        Verdict::Admitted
    );
    assert_eq!(
        case.admit(&edits, &case.plan(rows("project"))),
        Verdict::Mismatch,
        "the global view has no project level"
    );
}

/// An opaque value whose schema rules out null takes a null side as
/// absent; one that is untyped or may be null can't tell.
#[test]
fn an_opaque_value_that_cannot_be_null_has_an_absent_side() {
    for (declared, verdict) in [
        (
            json!({"type": "object", "x-ck-kind": "json"}),
            Verdict::Admitted,
        ),
        (
            json!({"type": ["object", "null"], "x-ck-kind": "json"}),
            Verdict::Unverified,
        ),
        (json!({"x-ck-kind": "json"}), Verdict::Unverified),
    ] {
        let case = Case::new("a", Level::User, json!({"blob": declared.clone()})).read(
            0,
            (json!({}), json!({})),
            (json!({}), json!({})),
        );
        let edits = [case.set("/blob", json!({"a": 1}))];
        let plan = case.plan(json!([row(
            "a",
            None,
            "/blob",
            (Some(Value::Null), "default"),
            (value(json!({"a": 1})), "user")
        )]));
        assert_eq!(case.admit(&edits, &plan), verdict, "{declared}");
    }
}

/// A report can count an absent list as empty. A change to settings must
/// still match the value and source that were actually read.
#[test]
fn a_missing_opaque_list_and_a_saved_empty_list_are_not_interchangeable() {
    let properties = json!({"budget": {"type":"object", "properties": {
        "when_unreachable": {"type":"string", "default":"keep_going"},
        "rules": {"type":"array", "x-ck-kind":"json", "x-ck-required":false,
            "items":{"type":"object"}}
    }}});
    let above = (
        json!({"budget":{"when_unreachable":"keep_going"}}),
        json!({"/budget/when_unreachable":"default"}),
    );
    let mut saved = above.clone();
    saved.0["budget"]["rules"] = json!([]);
    saved.1["/budget/rules"] = json!("user");
    let new = json!([{"id":"preview-1","category":"illustration","amount_nanos":2_000_000_000}]);
    for (had_list, shown) in [(false, above.clone()), (true, saved)] {
        let case = Case::new("demo", Level::User, properties.clone()).read(0, shown, above.clone());
        let edits = [case.set("/budget/rules", new.clone())];
        for (has_list, old, source) in [(false, Value::Null, "default"), (true, json!([]), "user")]
        {
            let change = user_row(
                "demo",
                "/budget/rules",
                (old, source),
                (new.clone(), "user"),
            );
            let verdict = case.admit(&edits, &case.plan(json!([change])));
            assert_eq!(
                verdict,
                if had_list == has_list {
                    Verdict::Admitted
                } else {
                    Verdict::Mismatch
                },
                "read list: {had_list}, plan starts with list: {has_list}"
            );
        }
    }
}

/// Replacing an existing map entry whole, or taking a member of it out,
/// leaves the entry its schema's defaults.
#[test]
fn an_existing_map_entry_keeps_its_defaults_when_replaced_or_reset() {
    let properties = json!({"models": {"type": "object", "additionalProperties": {
        "type": "object",
        "properties": {"x": {"type": "integer"}, "y": {"type": "integer", "default": 3}}
    }}});
    let replaced = Case::new("a", Level::User, properties.clone()).read(
        0,
        (
            json!({"models": {"bar": {"x": 1, "y": 3}}}),
            json!({"/models/bar/x": "user", "/models/bar/y": "default"}),
        ),
        (json!({}), json!({})),
    );
    let edits = [replaced.set("/models/bar", json!({"x": 5}))];
    let x = user_row("a", "/models/bar/x", (json!(1), "user"), (json!(5), "user"));
    assert_eq!(
        replaced.admit(&edits, &replaced.plan(json!([x.clone()]))),
        Verdict::Admitted
    );
    let y_gone = row(
        "a",
        None,
        "/models/bar/y",
        (value(json!(3)), "default"),
        (Some(Value::Null), "default"),
    );
    assert_eq!(
        replaced.admit(&edits, &replaced.plan(json!([x, y_gone]))),
        Verdict::Mismatch
    );

    let reset = Case::new("a", Level::User, properties).read(
        0,
        (
            json!({"models": {"bar": {"x": 1, "y": 7}}}),
            json!({"/models/bar/x": "user", "/models/bar/y": "user"}),
        ),
        (json!({}), json!({})),
    );
    let edits = [reset.remove("/models/bar/y")];
    let back = user_row(
        "a",
        "/models/bar/y",
        (json!(7), "user"),
        (json!(3), "default"),
    );
    assert_eq!(
        reset.admit(&edits, &reset.plan(json!([back]))),
        Verdict::Admitted
    );
    assert_eq!(
        reset.admit(&edits, &reset.plan(json!([]))),
        Verdict::Unverified
    );
}

/// An edit that isn't the draft's, the same project named twice as
/// affected, and a user-file write missing a member Subconscious publishes
/// for it are never this edit's plan.
#[test]
fn foreign_edits_twice_named_projects_and_incomplete_user_writes_are_refused() {
    let case = everywhere();
    let edits = [case.set("/limit", json!(8))];
    let elsewhere = DraftKey::new("a", Level::Workspace("W".into()));
    let foreign = [elsewhere.edit("/limit".into(), EditAction::Set(json!(8)))];
    assert_eq!(
        case.admit(&foreign, &case.plan(everywhere_rows())),
        Verdict::Mismatch
    );
    let twice = Synthetic::for_key(&case.key)
        .fields(everywhere_rows())
        .set("/affected_projects", json!(["B", "B"]))
        .plan(DIGEST);
    assert_eq!(case.admit(&edits, &twice), Verdict::Mismatch);
    for missing in ["path", "expected", "candidate_digest", "module_id"] {
        let plan = Synthetic::for_key(&case.key)
            .fields(everywhere_rows())
            .without(&format!("/apply_plan/edit_plan/write_back/0/{missing}"))
            .plan(DIGEST);
        assert_eq!(case.admit(&edits, &plan), Verdict::Mismatch, "{missing}");
    }
}

/// The module's settings watch listing these projects, each in its
/// workspace.
fn watch_of(rows: &[(&str, &str)]) -> Modules {
    Modules {
        stamped: true,
        modules: Vec::new(),
        projects: rows
            .iter()
            .map(|(project, workspace)| {
                serde_json::from_value::<ModuleRow>(json!({
                    "module_id": "a", "gated": true, "status": "adopted",
                    "project_id": project, "workspace_id": workspace
                }))
                .unwrap()
            })
            .collect(),
    }
}

/// The workspace edit's plan showing only B's row and naming only B.
fn b_only_plan(case: &Case) -> PlanView {
    Synthetic::for_key(&case.key)
        .fields(json!([row(
            "a",
            Some("B"),
            "/limit",
            (value(json!(4)), "workspace"),
            (value(json!(8)), "workspace")
        )]))
        .set("/affected_projects", json!(["B"]))
        .plan(DIGEST)
}

/// After the card opens, the watch comes to place A, a project the edited
/// workspace reaches, elsewhere than the registry does, though only B has
/// a row: the review is set aside, its cached Approve sends nothing, and it
/// stays so when the watch agrees again.
#[test]
fn a_watch_placing_a_reached_project_elsewhere_voids_the_open_review_for_good() {
    let mut case = workspace_case();
    case.state.modules = Some(Ok(watching(&["A", "B"])));
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let plan = b_only_plan(&case);
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
    let pressed = case.approve(&review).expect("the plan is admitted");
    case.state.modules = Some(Ok(watch_of(&[("A", "X"), ("B", "W")])));
    let closed = review.revalidate(&case.state, &case.reads);
    assert!(
        review
            .apply_sent(&case.state, &case.reads, &pressed.0, &pressed.1)
            .is_none(),
        "A is no longer confirmed in W, though only B had a visible change"
    );
    assert!(closed);
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_UNVERIFIED));
    case.state.modules = Some(Ok(watching(&["A", "B"])));
    assert!(case.approve(&review).is_none());
    assert!(
        review
            .apply_sent(&case.state, &case.reads, &pressed.0, &pressed.1)
            .is_none()
    );
}

/// The same disagreement while the plan is being made sets its reply aside,
/// even though the watch agrees again by the time it comes.
#[test]
fn a_disagreement_while_the_plan_is_made_sets_its_reply_aside() {
    let mut case = workspace_case();
    case.state.modules = Some(Ok(watching(&["A", "B"])));
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    case.state.modules = Some(Ok(watch_of(&[("A", "X"), ("B", "W")])));
    assert!(!review.revalidate(&case.state, &case.reads));
    case.state.modules = Some(Ok(watching(&["A", "B"])));
    let plan = b_only_plan(&case);
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
    assert!(case.approve(&review).is_none());
    assert_eq!(review.set_aside(&case.key), Some(words::PLAN_UNVERIFIED));
}

/// A disagreement about a project neither the registry nor the watch places
/// in the edited workspace leaves its review standing.
#[test]
fn a_disagreement_outside_the_reached_workspace_leaves_the_review_standing() {
    let mut case = workspace_case();
    case.state.modules = Some(Ok(watch_of(&[("A", "W"), ("B", "W"), ("Elsewhere", "X")])));
    let (mut review, id) = case.review(&[("/limit", json!(8))]);
    let plan = b_only_plan(&case);
    review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(plan));
    let pressed = case.approve(&review).expect("the plan is admitted");
    case.state.modules = Some(Ok(watch_of(&[("A", "W"), ("B", "W"), ("Elsewhere", "Y")])));
    assert!(!review.revalidate(&case.state, &case.reads));
    assert!(
        review
            .apply_sent(&case.state, &case.reads, &pressed.0, &pressed.1)
            .is_some()
    );
}

#[test]
fn a_plan_that_says_nothing_to_approve_or_leaves_a_part_out_is_never_admitted() {
    let make_case = || {
        Case::new("demo", Level::User, rules()).read(
            0,
            (
                json!({"rules": {"a/b~c": {"hosts": ["x", "y"]}}}),
                json!({"/rules/a~1b~0c/hosts": "user"}),
            ),
            (json!({}), json!({})),
        )
    };
    let path = "/rules/a~1b~0c/hosts";
    let base = make_case();
    let edits = [base.set(path, json!(["y", "x"]))];
    let plan = base.plan(json!([user_row(
        "demo",
        path,
        (json!(["x", "y"]), "user"),
        (json!(["y", "x"]), "user")
    )]));
    assert_eq!(
        base.admit(&edits, &plan),
        Verdict::Admitted,
        "the unmodified plan is the edit's own"
    );

    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut other = plan.clone();
        if kind == "nothing_to_approve" {
            other.nothing_to_approve = true;
        } else {
            other.waiting_modules = vec![crate::wire::settings::WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: "Chat Views is off, so its changed settings wait until it runs again."
                    .into(),
            }]
            .into();
        }
        assert_eq!(base.admit(&edits, &other), Verdict::Mismatch, "{kind}");

        // Through the editor's review: set aside as not matching, with no
        // card, no open plan and no approval operation to apply.
        let mut case = make_case();
        let (mut review, id) = case.review(&[(path, json!(["y", "x"]))]);
        review.receive_plan(&case.state, &case.reads, &id, PlanAnswer::Plan(other));
        assert!(
            review
                .card(&case.state, &case.reads, &case.key, HERE)
                .is_none()
        );
        assert!(
            review
                .open_plan(&case.state, &case.reads, &case.key, HERE)
                .is_none()
        );
        assert!(case.approve(&review).is_none());
        assert_eq!(review.set_aside(&case.key), Some(words::PLAN_MISMATCH));
    }
}
