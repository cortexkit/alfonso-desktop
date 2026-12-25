use alfonso_core::panes::settings::shared::admit_with_pair;
use alfonso_core::wire::settings::{
    Edit, EditAction, FileError, Layer, Schema, Show, ShowPair, decode_schema, decode_show,
};
use serde_json::{Value, json};

fn schema(module: &str, properties: Value) -> Schema {
    let reply = json!({
        "module_id": module, "schema_digest": "test",
        "schema": {"type": "object", "properties": properties}
    });
    decode_schema(&serde_json::to_vec(&reply).unwrap()).unwrap()
}

fn set(schema: &Schema, path: &str, value: Value) -> Edit {
    Edit {
        module_id: schema.module_id.clone(),
        layer: "fleet".into(),
        project_id: None,
        workspace_id: None,
        path: path.into(),
        action: EditAction::Set(value),
    }
}

fn admits(schema: &Schema, edit: &Edit, pair: &ShowPair, generation: u64) {
    let (checked, base) = admit_with_pair(schema, edit, pair).expect("matching pair must admit");
    assert_eq!(base, generation);
    let EditAction::Set(value) = &edit.action else {
        panic!("expected a whole-unit Set");
    };
    assert_eq!(
        serde_json::to_value(checked).unwrap(),
        json!({"module_id":schema.module_id, "layer":"fleet", "path":edit.path, "set":value})
    );
}

fn layer(name: &str, document: Value) -> Layer {
    Layer {
        layer: name.into(),
        workspace_id: None,
        project_id: None,
        document,
    }
}

fn pair(
    default: Value,
    fleet: Option<Value>,
    user: Value,
    above: (Value, Value),
    shown: (Value, Value),
) -> ShowPair {
    let mut layers = vec![layer("default", default)];
    if let Some(fleet) = fleet {
        layers.push(layer("fleet", fleet));
    }
    let mut pair = ShowPair {
        above: show(Some("fleet"), layers.clone(), above),
        shown: show(None, layers, shown),
    };
    pair.shown.layers.push(layer("user", user));
    pair
}

fn show(through: Option<&str>, layers: Vec<Layer>, (effective, sources): (Value, Value)) -> Show {
    Show {
        module_id: "a".into(),
        project_id: None,
        through: through.map(str::to_owned),
        base_generation: 3,
        effective,
        sources: serde_json::from_value(sources).unwrap(),
        layers,
        pending_plan: None,
        stamped: true,
        file_error: None,
        dependencies: Vec::new(),
        notes: Vec::new(),
    }
}

fn recorded_show(fixture: &str) -> Show {
    let wrapper: Value = serde_json::from_str(fixture).unwrap();
    decode_show(&serde_json::to_vec(&wrapper["reply"]).unwrap()).unwrap()
}

macro_rules! example {
    ($name:literal) => {
        ShowPair {
            shown: recorded_show(include_str!(concat!(
                "../../../../fixtures/config-settings-v1/",
                $name,
                "-show.json"
            ))),
            above: recorded_show(include_str!(concat!(
                "../../../../fixtures/config-settings-v1/",
                $name,
                "-show-through-fleet.json"
            ))),
        }
    };
}

#[test]
fn recorded_pairs_distinguish_absence_empty_and_equal_local_values() {
    let a = example!("fleet-map-a-absent");
    let b = example!("fleet-map-b-populated");
    let c = example!("fleet-map-c-clear-project");
    let k = example!("fleet-map-k-first-copy-same-values");
    let schema = schema(
        "demo",
        json!({"spend_limits":{"type":"object", "properties": {
            "project":{"type":"object", "x-ck-fleet":true, "additionalProperties": {
                "type":"object", "properties":{"amount":{"type":"number"}, "period":{"type":"string"}}
            }}
        }}}),
    );
    let path = "/spend_limits/project";
    let amount = "/spend_limits/project/team/amount";
    let edit = set(
        &schema,
        path,
        json!({"other":{"amount":10,"period":"month"}}),
    );
    for pair in [&a, &b, &c, &k] {
        admits(&schema, &edit, pair, 0);
    }
    assert_eq!(a.shown.value_at(path), k.shown.value_at(path));
    assert_eq!(c.shown.value_at(path), Some(&json!({})));

    let mut false_copy = k;
    false_copy
        .shown
        .sources
        .insert(amount.into(), "fleet".into());
    assert!(
        admit_with_pair(&schema, &edit, &false_copy).is_none(),
        "K has a user copy"
    );

    let mut stale_effective = a.clone();
    stale_effective.shown.layers[2] = b.shown.layers[2].clone();
    assert!(admit_with_pair(&schema, &edit, &stale_effective).is_none());

    let mut wrong_source = b.clone();
    wrong_source
        .shown
        .sources
        .insert(amount.into(), "fleet".into());
    assert!(admit_with_pair(&schema, &edit, &wrong_source).is_none());

    let mut different_fleet = ShowPair {
        shown: b.shown,
        above: a.above.clone(),
    };
    different_fleet.shown.layers[1]
        .document
        .pointer_mut(amount)
        .map(|value| *value = json!(99))
        .unwrap();
    assert!(admit_with_pair(&schema, &edit, &different_fleet).is_none());

    let mut false_clear = a;
    *false_clear.shown.effective.pointer_mut(path).unwrap() = json!({});
    false_clear
        .shown
        .sources
        .retain(|key, _| !key.starts_with("/spend_limits/project/"));
    false_clear
        .shown
        .sources
        .insert(path.into(), "default".into());
    assert!(
        admit_with_pair(&schema, &edit, &false_clear).is_none(),
        "A has no local clear"
    );
}

#[test]
fn through_fleet_can_hold_unrelated_values_or_only_defaults() {
    let schema = schema("a", json!({"limit":{"type":"integer", "x-ck-fleet":true}}));
    let edit = set(&schema, "/limit", json!(3));
    for (sample, generation, soft) in [
        (
            include_str!("../../../../fixtures/config-settings-v1/fleet-show-through-fleet.json"),
            2,
            Some(json!(7)),
        ),
        (
            include_str!(
                "../../../../fixtures/config-settings-v1/fleet-show-through-fleet-default.json"
            ),
            1,
            None,
        ),
    ] {
        let above = recorded_show(sample);
        assert_eq!(above.effective.pointer("/limits/soft"), soft.as_ref());
        let mut shown = above.clone();
        shown.through = None;
        shown.layers.push(layer("user", json!({"local":2})));
        shown.effective["local"] = json!(2);
        shown.sources.insert("/local".into(), "user".into());
        admits(&schema, &edit, &ShowPair { shown, above }, generation);
    }
}

fn split_budget_schema() -> Schema {
    let reply: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-plan.json"
    ))
    .unwrap();
    let entry = &reply["reply"]["view"]["plan"]["changeset"]["apply_plan"]["snapshot"][r#"{"Declaration":"demo"}"#];
    schema(
        "demo",
        entry["value"]["value"]["value"]["schema"]["properties"].clone(),
    )
}

const DAY: &str = "/spend_limits/overall/day_usd";

#[test]
fn both_separately_marked_periods_can_be_reviewed_with_or_without_a_local_day() {
    let schema = split_budget_schema();
    for pair in [
        example!("fleet-split-h-day-here"),
        example!("fleet-split-i-day-back-to-shared"),
    ] {
        for path in [DAY, "/spend_limits/overall/month_usd"] {
            let edit = set(&schema, path, json!(32.5));
            admits(&schema, &edit, &pair, 0);
            let remove = Edit {
                action: EditAction::Remove,
                ..edit
            };
            let (cleared, generation) = admit_with_pair(&schema, &remove, &pair).unwrap();
            assert_eq!(generation, 0);
            assert_eq!(
                serde_json::to_value(cleared).unwrap(),
                json!({
                    "module_id":"demo", "layer":"fleet", "path":path, "remove":true
                })
            );
        }
    }
}

fn omit_day(show: &mut Show) {
    let parent = &mut show.effective["spend_limits"]["overall"];
    assert!(parent.as_object_mut().unwrap().remove("day_usd").is_some());
    assert!(show.sources.remove(DAY).is_some());
}

#[test]
fn a_local_day_cannot_be_missing_from_the_effective_read() {
    let schema = split_budget_schema();
    let edit = set(&schema, DAY, json!(25));
    let mut pair = example!("fleet-split-h-day-here");
    admits(&schema, &edit, &pair, 0);
    omit_day(&mut pair.shown);
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "local 75 disappeared"
    );
}

#[test]
fn both_halves_cannot_omit_the_same_reported_fleet_amount() {
    let schema = split_budget_schema();
    let edit = set(&schema, DAY, json!(25));
    let mut pair = example!("fleet-split-i-day-back-to-shared");
    admits(&schema, &edit, &pair, 0);
    omit_day(&mut pair.above);
    omit_day(&mut pair.shown);
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "shared 100 disappeared"
    );
    for show in [&mut pair.shown, &mut pair.above] {
        let parent = &mut show.layers[1].document["spend_limits"]["overall"];
        assert!(parent.as_object_mut().unwrap().remove("day_usd").is_some());
    }
    admits(&schema, &edit, &pair, 0);
}

#[test]
fn an_explicit_member_cannot_disappear_beside_another_member() {
    let schema = split_budget_schema();
    let edit = set(&schema, "/spend_limits/project", json!({}));
    let mut pair = example!("fleet-map-b-populated");
    admits(&schema, &edit, &pair, 0);
    let team = &mut pair.shown.effective["spend_limits"]["project"]["team"];
    assert!(team.as_object_mut().unwrap().remove("amount").is_some());
    assert!(
        pair.shown
            .sources
            .remove("/spend_limits/project/team/amount")
            .is_some()
    );
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "team period present but explicit amount missing"
    );
}

#[test]
fn an_effective_leaf_and_its_container_cannot_both_claim_a_source() {
    let schema = split_budget_schema();
    let edit = set(&schema, DAY, json!(25));
    let mut pair = example!("fleet-split-h-day-here");
    admits(&schema, &edit, &pair, 0);
    assert!(
        pair.shown
            .sources
            .insert("/spend_limits/overall".into(), "user".into())
            .is_none()
    );
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "container and daily limit both sourced"
    );
}

#[test]
fn explicit_empty_objects_arrays_and_null_cannot_disappear() {
    for (kind, literal) in [
        ("object", json!({})),
        ("array", json!([1])),
        ("null", json!(null)),
    ] {
        let schema = schema("a", json!({"unit":{"type":kind, "x-ck-fleet":true}}));
        let edit = set(&schema, "/unit", literal.clone());
        for source in ["default", "fleet", "user"] {
            let document = json!({"unit":literal});
            let sourced = (document.clone(), json!({"/unit":source}));
            let absent = (json!({}), json!({}));
            let mut pair = pair(
                if source == "default" {
                    document.clone()
                } else {
                    json!({})
                },
                (source == "fleet").then(|| document.clone()),
                if source == "user" {
                    document
                } else {
                    json!({})
                },
                if source == "user" {
                    absent.clone()
                } else {
                    sourced.clone()
                },
                sourced,
            );
            admits(&schema, &edit, &pair, 3);
            for show in [&mut pair.shown, &mut pair.above] {
                show.effective = absent.0.clone();
                show.sources.clear();
            }
            assert!(
                admit_with_pair(&schema, &edit, &pair).is_none(),
                "{source} {kind} disappeared"
            );
        }
    }
}

#[test]
fn a_source_on_a_similarly_named_sibling_does_not_cover_the_unit() {
    let schema = schema(
        "a",
        json!({"sec/tion":{"type":"object", "properties":{
            "unit":{"type":"integer", "x-ck-fleet":true}
        }}}),
    );
    let edit = set(&schema, "/sec~1tion/unit", json!(1));
    let value = json!({"sec/tion":{"unit":1}, "sec/tion_other":{}});
    let sources = json!({"/sec~1tion/unit":"default", "/sec~1tion_other":"default"});
    let mut present = pair(
        value.clone(),
        None,
        json!({}),
        (value.clone(), sources.clone()),
        (value, sources),
    );
    admits(&schema, &edit, &present, 3);
    present.shown.sources.insert("".into(), "default".into());
    assert!(
        admit_with_pair(&schema, &edit, &present).is_none(),
        "the document root is an ancestor"
    );

    let empty = json!({"sec/tion":{}});
    let sourced = (empty.clone(), json!({"/sec~1tion":"default"}));
    let absent = pair(empty, None, json!({}), sourced.clone(), sourced);
    admits(&schema, &edit, &absent, 3);
}

#[test]
fn a_non_object_ancestor_can_block_an_inherited_child_but_cannot_supply_one() {
    let schema = schema(
        "a",
        json!({"parent":{"type":["object", "array", "null"], "properties":{
            "0":{"type":"integer", "x-ck-fleet":true}
        }}}),
    );
    let edit = set(&schema, "/parent/0", json!(7));
    for blocker in [json!([8]), json!(null)] {
        let fleet = json!({"parent":blocker});
        let sourced = (fleet.clone(), json!({"/parent":"fleet"}));
        let mut pair = pair(
            json!({"parent":{"0":1}}),
            Some(fleet),
            json!({}),
            sourced.clone(),
            sourced,
        );
        admits(&schema, &edit, &pair, 3);
        for show in [&mut pair.shown, &mut pair.above] {
            show.effective["parent"] = json!({"0":1});
            show.sources.remove("/parent");
            show.sources.insert("/parent/0".into(), "default".into());
        }
        assert!(
            admit_with_pair(&schema, &edit, &pair).is_none(),
            "ancestor blocks the default child"
        );
    }
}

fn limits(monthly: i32) -> Schema {
    schema(
        "a",
        json!({"unit":{"type":"object", "x-ck-fleet":true, "properties":{
            "daily":{"type":"integer"}, "monthly":{"type":"integer", "default":monthly}
        }}}),
    )
}

fn split_limits() -> ShowPair {
    pair(
        json!({}),
        Some(json!({"unit":{"daily":10,"monthly":50}})),
        json!({"unit":{"daily":4}}),
        (
            json!({"unit":{"daily":10,"monthly":50}}),
            json!({"/unit/daily":"fleet","/unit/monthly":"fleet"}),
        ),
        (
            json!({"unit":{"daily":4,"monthly":20}}),
            json!({"/unit/daily":"user","/unit/monthly":"default"}),
        ),
    )
}

#[test]
fn local_unit_suppresses_the_entire_fleet_unit() {
    let schema = limits(20);
    let edit = set(&schema, "/unit", json!({"daily":8,"monthly":24}));
    let mut pair = split_limits();
    admits(&schema, &edit, &pair, 3);

    pair.shown.effective["unit"]["monthly"] = json!(50);
    pair.shown
        .sources
        .insert("/unit/monthly".into(), "fleet".into());
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "omitting a local member does not make fleet contribute it"
    );
}

#[test]
fn a_missing_default_leaf_needs_the_declared_value() {
    let schema = limits(20);
    let edit = set(&schema, "/unit", json!({"daily":8}));
    let mut pair = split_limits();
    admits(&schema, &edit, &pair, 3);
    assert!(
        admit_with_pair(&limits(21), &edit, &pair).is_none(),
        "the declared default changed"
    );

    // The default document supplied the object, so this is not a member of
    // an object that only exists because a higher layer added it.
    for show in [&mut pair.shown, &mut pair.above] {
        show.layers[0].document["unit"] = json!({});
    }
    assert!(admit_with_pair(&schema, &edit, &pair).is_none());
}

#[test]
fn typed_map_entries_can_materialize_member_defaults() {
    for (keyword, typed) in [
        (
            "additionalProperties",
            json!({"type":"object", "properties": {
                "value":{"type":"number"}, "empty":{"type":"object", "default":{}},
                "optional":{"type":"boolean"}
            }}),
        ),
        (
            "patternProperties",
            json!({"^a": {"type":"object", "properties": {
                "value":{"type":"number"}, "empty":{"type":"object", "default":{}},
                "optional":{"type":"boolean"}
            }}}),
        ),
    ] {
        let schema = schema(
            "a",
            json!({"unit":{"type":"object", "x-ck-fleet":true, (keyword):typed}}),
        );
        let edit = set(&schema, "/unit", json!({}));
        let effective = (
            json!({"unit":{"a/b~":{"value":7,"empty":{}}}}),
            json!({
                "/unit/a~1b~0/value":"fleet", "/unit/a~1b~0/empty":"default"
            }),
        );
        let mut pair = pair(
            json!({"unit":{}}),
            Some(json!({"unit":{"a/b~":{"value":7}}})),
            json!({}),
            effective.clone(),
            effective,
        );
        admits(&schema, &edit, &pair, 3);
        pair.above.sources.remove("/unit/a~1b~0/empty");
        pair.shown.sources.remove("/unit/a~1b~0/empty");
        assert!(
            admit_with_pair(&schema, &edit, &pair).is_none(),
            "the empty member needs a leaf source"
        );
    }
}

#[test]
fn wrong_read_scope_layer_order_and_file_errors_are_refused() {
    let schema = limits(20);
    let edit = set(&schema, "/unit", json!({"daily":8}));
    let valid = split_limits();
    admits(&schema, &edit, &valid, 3);
    for (label, corrupt) in [
        (
            "shown order",
            (|p| p.shown.layers.swap(1, 2)) as fn(&mut ShowPair),
        ),
        ("above order", |p| p.above.layers.swap(0, 1)),
        ("missing user", |p| p.shown.layers.truncate(2)),
        ("extra user above", |p| {
            p.above.layers.push(layer("user", json!({})))
        }),
        ("repeated fleet", |p| {
            p.shown.layers[2].layer = "fleet".into()
        }),
        ("module", |p| p.shown.module_id = "other".into()),
        ("generation", |p| p.above.base_generation += 1),
        ("wrong through", |p| p.above.through = None),
        ("shown through", |p| p.shown.through = Some("user".into())),
        ("project read", |p| p.above.project_id = Some("p".into())),
        ("project layer", |p| {
            p.shown.layers[2].project_id = Some("p".into())
        }),
        ("workspace layer", |p| {
            p.above.layers[1].workspace_id = Some("w".into())
        }),
        ("non-object layer", |p| {
            p.shown.layers[2].document = json!(null)
        }),
        ("inconsistent default", |p| {
            p.above.layers[0].document["unit"] = json!({})
        }),
    ] {
        let mut pair = valid.clone();
        corrupt(&mut pair);
        assert!(admit_with_pair(&schema, &edit, &pair).is_none(), "{label}");
    }
    let file_error = FileError {
        code: "parse".into(),
        message: "file unreadable".into(),
        layer: None,
        path: None,
        pointer: None,
    };
    let mut shown_error = valid.clone();
    shown_error.shown.file_error = Some(file_error.clone());
    assert!(admit_with_pair(&schema, &edit, &shown_error).is_none());
    let mut above_error = valid;
    above_error.above.file_error = Some(file_error);
    assert!(admit_with_pair(&schema, &edit, &above_error).is_none());
}

#[test]
fn lower_sources_and_effective_children_of_non_objects_are_refused() {
    let schema = limits(20);
    let edit = set(&schema, "/unit", json!({}));
    let mut pair = pair(
        json!({"unit":{"daily":10}}),
        Some(json!({"unit":{"daily":10}})),
        json!({}),
        (json!({"unit":{"daily":10}}), json!({"/unit/daily":"fleet"})),
        (json!({"unit":{"daily":10}}), json!({"/unit/daily":"fleet"})),
    );
    admits(&schema, &edit, &pair, 3);
    for show in [&mut pair.above, &mut pair.shown] {
        show.sources.insert("/unit/daily".into(), "default".into());
    }
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "equal values do not let default outrank fleet"
    );

    for show in [&mut pair.above, &mut pair.shown] {
        show.layers[1].document["unit"] = json!([10]);
    }
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "the fleet array blocks an effective child"
    );

    for show in [&mut pair.above, &mut pair.shown] {
        show.layers.remove(1);
    }
    admits(&schema, &edit, &pair, 3);
    for show in [&mut pair.above, &mut pair.shown] {
        show.sources.insert("/unit/daily".into(), "fleet".into());
    }
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "an absent fleet layer cannot supply a leaf"
    );
}

#[test]
fn coverage_uses_pointer_components_and_indivisible_values() {
    let schema = schema(
        "a",
        json!({"unit/~":{"type":"object", "x-ck-fleet":true, "properties":{
            "opaque":{"x-ck-kind":"json"}, "list":{"type":"array"}, "scalar":{"type":"null"}
        }}}),
    );
    let edit = set(&schema, "/unit~1~0", json!({}));
    let value = json!({"unit/~":{"opaque":{"a":1},"list":[{"b":2}],"scalar":null}});
    let sources = json!({"/unit~1~0/opaque":"default","/unit~1~0/list":"default","/unit~1~0/scalar":"default"});
    let mut pair = pair(
        value.clone(),
        None,
        json!({}),
        (value.clone(), sources.clone()),
        (value, sources),
    );
    pair.shown
        .sources
        .insert("/unit~1~0_suffix/opaque".into(), "user".into());
    admits(&schema, &edit, &pair, 3);
    for non_leaf in [
        "/unit~1~0",
        "/unit~1~0/list/0/b",
        "/unit~1~0/opaque/a",
        "/unit~1~0/missing",
    ] {
        let mut extra = pair.clone();
        for show in [&mut extra.above, &mut extra.shown] {
            show.sources.insert(non_leaf.into(), "default".into());
        }
        assert!(
            admit_with_pair(&schema, &edit, &extra).is_none(),
            "extra source at {non_leaf}"
        );
    }
    for show in [&mut pair.above, &mut pair.shown] {
        show.sources.remove("/unit~1~0/list");
        show.sources
            .insert("/unit~1~0/list/0/b".into(), "default".into());
    }
    assert!(
        admit_with_pair(&schema, &edit, &pair).is_none(),
        "array children cannot supply its source"
    );
}
