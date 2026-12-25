use alfonso_core::panes::settings::shared::admit_edit;
use alfonso_core::wire::settings::{Edit, EditAction, Schema, decode_schema};
use serde_json::{Value, json};

const MODULE: &str = "sample-fleet";

fn schema(raw: Value) -> Schema {
    let reply = json!({"schema": raw, "module_id": MODULE, "schema_digest": "test"});
    decode_schema(&serde_json::to_vec(&reply).unwrap())
        .expect("the wire decoder accepts the declaration")
}

fn limits_schema() -> Value {
    serde_json::from_str::<Value>(include_str!(
        "../../../../fixtures/config-settings-v1/schema-fleet.reply.json"
    ))
    .unwrap()["schema"]
        .clone()
}

fn edit(path: &str, action: EditAction) -> Edit {
    Edit {
        module_id: MODULE.into(),
        layer: "fleet".into(),
        workspace_id: None,
        project_id: None,
        path: path.into(),
        action,
    }
}

fn set(path: &str, value: Value) -> Edit {
    edit(path, EditAction::Set(value))
}

fn admits(raw: Value, edit: &Edit) {
    let edits: Vec<_> = admit_edit(&schema(raw), edit).into_iter().collect();
    assert_eq!(edits.len(), 1, "{} must admit exactly one edit", edit.path);
    let mut expected = json!({"module_id": MODULE, "layer": "fleet", "path": edit.path});
    match &edit.action {
        EditAction::Set(value) => expected["set"] = value.clone(),
        EditAction::Remove => expected["remove"] = json!(true),
    }
    assert_eq!(serde_json::to_value(&edits[0]).unwrap(), expected);
}

fn refuses(raw: Value, edit: &Edit) {
    let schema = schema(raw);
    assert!(
        admit_edit(&schema, edit).is_none(),
        "{} unexpectedly admitted under {}",
        edit.path,
        schema.raw
    );
}

fn unit(declaration: Value) -> Value {
    json!({"type": "object", "properties": {"unit": declaration}})
}

#[test]
fn one_branch_cannot_mark_an_unmarked_alternative_for_sharing() {
    let mut raw = unit(json!({"oneOf": [
        {"type": "object", "x-ck-fleet": true, "properties": {"daily": {"type":"integer"}}},
        {"type": "boolean"}
    ]}));
    let switch = set("/unit", json!(true));
    let object = set("/unit", json!({"daily": 12}));
    let remove = edit("/unit", EditAction::Remove);
    refuses(raw.clone(), &switch);
    refuses(raw.clone(), &object);
    refuses(raw.clone(), &remove);

    let mut single = raw.clone();
    single["properties"]["unit"]["oneOf"]
        .as_array_mut()
        .unwrap()
        .pop();
    admits(single.clone(), &object);
    admits(single, &remove);

    let group = &mut raw["properties"]["unit"];
    group["oneOf"][0]
        .as_object_mut()
        .unwrap()
        .remove("x-ck-fleet");
    group["x-ck-fleet"] = json!(true);
    admits(raw.clone(), &switch);
    admits(raw.clone(), &object);
    admits(raw, &remove);
}

#[test]
fn an_edit_cannot_break_a_fixed_parent_value() {
    let raw = unit(json!({"type":"object", "properties": {
        "daily":{"type":"integer", "x-ck-fleet":true}
    }}));
    let daily = set("/unit/daily", json!(12));
    admits(raw.clone(), &daily);
    let mut parallel = raw.clone();
    parallel["patternProperties"] = json!({"^unit$": {"type": "object", "properties": {
        "daily": {"type": "integer"}
    }}});
    admits(parallel.clone(), &daily);
    for (keyword, limit, root_limit) in [
        ("const", json!({"daily":10}), json!({"unit":{"daily":10}})),
        (
            "enum",
            json!([{"daily":10}]),
            json!([{"unit":{"daily":10}}]),
        ),
    ] {
        let mut restricted = raw.clone();
        restricted["properties"]["unit"][keyword] = limit.clone();
        refuses(restricted, &daily);

        let mut restricted = raw.clone();
        restricted[keyword] = root_limit;
        refuses(restricted, &daily);

        let mut restricted = parallel.clone();
        restricted["patternProperties"]["^unit$"][keyword] = limit;
        refuses(restricted, &daily);
    }
}

#[test]
fn a_named_setting_needs_an_object_root() {
    let mut raw = unit(json!({"type":"number", "x-ck-fleet":true}));
    let amount = set("/unit", json!(1.25));
    admits(raw.clone(), &amount);
    for not_object in [json!("array"), json!(["array", "null"])] {
        raw["type"] = not_object;
        refuses(raw.clone(), &amount);
    }
    raw["type"] = json!(["array", "object"]);
    admits(raw, &amount);
}

#[test]
fn daily_and_project_settings_admit_only_their_recorded_units() {
    let reply: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-plan.json"
    ))
    .unwrap();
    let raw = reply["reply"]["view"]["plan"]["changeset"]["apply_plan"]["snapshot"][r#"{"Declaration":"demo"}"#]["value"]["value"]["value"]["schema"].clone();
    for name in ["day_usd", "month_usd"] {
        let path = format!("/spend_limits/overall/{name}");
        admits(raw.clone(), &set(&path, json!(1.25)));
        admits(raw.clone(), &edit(&path, EditAction::Remove));
    }
    refuses(
        raw.clone(),
        &set("/spend_limits/overall", json!({"day_usd": 1.25})),
    );
    let path = "/spend_limits/project";
    admits(
        raw.clone(),
        &set(path, json!({"p1":{"amount":10,"period":"month"}})),
    );
    refuses(raw.clone(), &set(path, json!({"p1":{"amount":10}})));
    refuses(raw, &set("/spend_limits/project/p1/amount", json!(12)));
}

#[test]
fn only_the_full_user_editable_unit_becomes_a_fleet_edit() {
    let raw = limits_schema();
    let full = set("/limits", json!({"daily": 12}));
    admits(raw.clone(), &full);
    admits(raw.clone(), &set("/limits", json!({})));
    admits(raw.clone(), &edit("/limits", EditAction::Remove));
    refuses(raw.clone(), &set("/limits/daily", json!(12)));
    refuses(raw.clone(), &set("/limits/unknown", json!(12)));
    refuses(raw.clone(), &set("/limits", json!({"daily": "12"})));
    for wrong in [
        Edit {
            layer: "user".into(),
            ..full.clone()
        },
        Edit {
            project_id: Some("project".into()),
            ..full.clone()
        },
        Edit {
            workspace_id: Some("workspace".into()),
            ..full.clone()
        },
        Edit {
            module_id: "another-module".into(),
            ..full.clone()
        },
    ] {
        refuses(raw.clone(), &wrong);
    }

    let list = unit(json!({"x-ck-fleet": true, "type": "array", "items": {"type": "number"}}));
    admits(list.clone(), &set("/unit", json!([])));
    admits(list.clone(), &set("/unit", json!([0, 12.5])));
    refuses(list, &set("/unit/0", json!(12.5)));
}

#[test]
fn recorded_declaration_refusals_each_have_a_one_change_positive_control() {
    let cases: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/config-settings-v1/schema-fleet-refusals.json"
    ))
    .unwrap();
    let cases = cases.as_object().unwrap();
    assert_eq!(cases.len(), 3);
    for (name, sample) in cases {
        // The folder must be a valid string even in the negative control;
        // otherwise the ordinary type check would suffice to refuse the edit.
        let full = if name == "path_below_mark" {
            set("/limits", json!({"daily": "/tmp"}))
        } else {
            set("/limits", json!({"daily": 12}))
        };
        let mut raw = sample["schema"].clone();
        refuses(raw.clone(), &full);
        let limits = &mut raw["properties"]["limits"];
        match name.as_str() {
            "path_below_mark" => {
                assert_eq!(
                    limits["properties"]["daily"]
                        .as_object_mut()
                        .unwrap()
                        .remove("x-ck-kind"),
                    Some(json!("path"))
                );
            }
            "nested_mark" => {
                refuses(sample["schema"].clone(), &set("/limits/daily", json!(12)));
                limits["properties"]["daily"]
                    .as_object_mut()
                    .unwrap()
                    .remove("x-ck-fleet");
            }
            "false_mark" => limits["x-ck-fleet"] = json!(true),
            _ => panic!("unknown recorded case {name}"),
        }
        admits(raw, &full);
    }
}

#[test]
fn shared_budget_accepts_both_directions_of_a_signed_bounded_edit() {
    for bytes in [
        include_bytes!(
            "../../../../fixtures/config-settings-v1/fleet-bound-h-fleet-lower-plan.json"
        )
        .as_slice(),
        include_bytes!(
            "../../../../fixtures/config-settings-v1/fleet-bound-i-fleet-raise-plan.json"
        )
        .as_slice(),
    ] {
        let case: Value = serde_json::from_slice(bytes).unwrap();
        let request = &case["request"]["edits"][0];
        let mut declaration = schema(json!({"type":"object", "properties":{
            "spend_limits":{"type":"object", "properties":{
                "overall":{"type":"object", "properties":{
                    "day_usd":{"type":"number", "minimum":0, "x-ck-fleet":true, "x-ck-bound":"lower_only"}
                }}
            }}
        }}));
        declaration.module_id = request["module_id"].as_str().unwrap().into();
        let mut intended = set("/spend_limits/overall/day_usd", request["set"].clone());
        intended.module_id = declaration.module_id.clone();
        assert_eq!(
            serde_json::to_value(admit_edit(&declaration, &intended).unwrap()).unwrap(),
            *request
        );
        intended.action = EditAction::Set(json!(-1));
        assert!(admit_edit(&declaration, &intended).is_none());
    }
}

#[test]
fn a_shared_unit_accepts_valid_override_bounds_but_not_unknown_comparisons() {
    for (definition, value) in [
        (
            json!({"type":"integer", "x-ck-bound":"raise_only"}),
            json!(1),
        ),
        (
            json!({"type":"boolean", "x-ck-bound":"lower_only", "x-ck-ordering":[true,false]}),
            json!(false),
        ),
        (
            json!({"type":"string", "enum":["one","two"], "x-ck-ordering":["two","one"], "x-ck-bound":"raise_only"}),
            json!("one"),
        ),
        (
            json!({"type":"string", "oneOf":[{"const":"one","title":"One"},{"const":"two","title":"Two"}], "x-ck-ordering":["two","one"], "x-ck-bound":"lower_only"}),
            json!("one"),
        ),
        (
            json!({"type":"array", "items":{"type":"string"}, "x-ck-bound":"subset_only"}),
            json!(["one"]),
        ),
    ] {
        let mut raw = limits_schema();
        raw["properties"]["limits"]["properties"]["daily"] = definition;
        let change = set("/limits", json!({"daily":value}));
        admits(raw.clone(), &change);
        refuses(raw.clone(), &set("/limits/daily", value));
        raw["properties"]["limits"]["properties"]["daily"]["x-ck-bound"] = json!("unknown");
        refuses(raw, &change);
    }
    for order in [
        json!(["one"]),
        json!(["one", "one"]),
        json!(["two", "extra"]),
        Value::Null,
    ] {
        let raw = unit(
            json!({"type":"string", "enum":["one","two"], "x-ck-ordering":order,
            "x-ck-fleet":true, "x-ck-bound":"raise_only"}),
        );
        refuses(raw, &set("/unit", json!("one")));
    }
    for bound in [json!(false), json!("subset_only"), Value::Null] {
        refuses(
            unit(json!({"type":"integer","x-ck-fleet":true,"x-ck-bound":bound})),
            &set("/unit", json!(1)),
        );
    }
}

#[test]
fn an_ancestor_must_allow_user_at_every_segment_including_the_raw_root() {
    let mut raw = limits_schema();
    let group = &mut raw["properties"]["limits"];
    group.as_object_mut().unwrap().remove("x-ck-fleet");
    group["properties"]["daily"]["x-ck-fleet"] = json!(true);
    let child = set("/limits/daily", json!(12));

    raw["properties"]["limits"]["x-ck-layers"] = json!(["project"]);
    refuses(raw.clone(), &child);
    raw["properties"]["limits"]["x-ck-layers"] = json!(["user"]);
    admits(raw.clone(), &child);

    raw["x-ck-layers"] = json!(["project"]);
    refuses(raw.clone(), &child);
    raw["x-ck-layers"] = json!(["user"]);
    admits(raw, &child);
}

#[test]
fn false_non_boolean_and_dynamic_marks_cannot_admit_an_edit() {
    for mark in [json!(false), json!(1), json!("true"), Value::Null] {
        refuses(
            unit(json!({"type": "integer", "x-ck-fleet": mark})),
            &set("/unit", json!(2)),
        );
    }
    let entry = set("/unit/entry", json!(12));
    let whole_map = set("/unit", json!({}));
    for template in ["additionalProperties", "patternProperties"] {
        let mut raw = unit(json!({"type": "object", "x-ck-fleet": true}));
        let marked = json!({"type": "integer", "x-ck-fleet": true});
        raw["properties"]["unit"][template] = if template == "patternProperties" {
            json!({"^entry$": marked})
        } else {
            marked
        };
        refuses(raw.clone(), &entry);
        refuses(raw, &whole_map);
    }
    let array = unit(json!({"type": "array", "x-ck-fleet": true,
        "items": {"type": "integer", "x-ck-fleet": true}}));
    refuses(array, &set("/unit", json!([])));
}

#[test]
fn admission_only_follows_exact_static_pointer_components() {
    let raw = json!({"type": "object", "properties": {
        "route": {"type": "integer", "x-ck-fleet": true},
        "routes": {"type": "integer"},
        "a/b~c": {"type": "integer", "x-ck-fleet": true}
    }});
    admits(raw.clone(), &set("/a~1b~0c", json!(12)));
    refuses(raw.clone(), &set("/a/b~0c", json!(12)));
    refuses(raw.clone(), &set("/routes", json!(12)));
    refuses(raw, &set("", json!(12)));
}

#[test]
fn the_marked_value_must_pass_named_and_overlapping_rules_at_every_level() {
    let mut raw = limits_schema();
    raw["properties"]["limits"]
        .as_object_mut()
        .unwrap()
        .remove("x-ck-fleet");
    raw["properties"]["limits"]["properties"]["daily"]["x-ck-fleet"] = json!(true);
    let daily = set("/limits/daily", json!(12));

    let mut named = raw.clone();
    named["properties"]["limits"]["patternProperties"] = json!({"^daily$": {"maximum": 10}});
    refuses(named.clone(), &daily);
    named["properties"]["limits"]["patternProperties"]["^daily$"]["maximum"] = json!(12);
    admits(named, &daily);

    let mut root = raw.clone();
    root["patternProperties"] = json!({"^limits$": {"type": "object", "properties": {
        "daily": {"type": "integer", "maximum": 10}
    }}});
    refuses(root.clone(), &daily);
    root["patternProperties"]["^limits$"]["properties"]["daily"]["maximum"] = json!(12);
    admits(root, &daily);

    raw["patternProperties"] = json!({"^limits$": {"type": "object"}});
    refuses(raw, &daily);
}

#[test]
fn admission_does_not_use_the_editors_fallback_for_malformed_patterns() {
    let mut raw = unit(json!({"type": "object", "x-ck-fleet": true,
        "patternProperties": {"[": {"type": "integer"}}, "unevaluatedProperties": false}));
    let full = set("/unit", json!({"daily": 12}));
    refuses(raw.clone(), &full);
    // The local validator still uses the sole template in this case.
    let parsed = schema(raw.clone());
    let EditAction::Set(value) = &full.action else {
        unreachable!()
    };
    assert!(
        alfonso_core::panes::settings::validation::validate(&parsed.fields[0], value, "/unit")
            .is_none()
    );
    raw["properties"]["unit"]["patternProperties"] = json!({"^daily$": {"type": "integer"}});
    admits(raw, &full);
}

#[test]
fn closed_objects_require_a_rule_for_every_member_even_inside_templates() {
    let mut limits = limits_schema();
    let extra = set("/limits", json!({"daily": 12, "other": 1}));
    admits(limits.clone(), &set("/limits", json!({"daily": 12})));
    refuses(limits.clone(), &extra);
    limits["properties"]["limits"]["additionalProperties"] = json!({"type": "integer"});
    admits(limits, &extra);

    let closed = json!({"type": "object", "additionalProperties": false,
        "properties": {"daily": {"type": "integer"}}});
    let list = unit(json!({"type": "array", "x-ck-fleet": true, "items": closed}));
    admits(list.clone(), &set("/unit", json!([{"daily": 12}])));
    refuses(list, &set("/unit", json!([{"daily": 12, "other": 1}])));
    let map = unit(json!({"type": "object", "x-ck-fleet": true, "additionalProperties": closed}));
    admits(map.clone(), &set("/unit", json!({"day": {"daily": 12}})));
    refuses(
        map,
        &set("/unit", json!({"day": {"daily": 12, "other": 1}})),
    );
}

#[test]
fn untouched_optional_members_and_map_templates_cannot_hide_restrictions() {
    for (attribute, forbidden) in [
        ("x-ck-kind", json!("credential_ref")),
        ("x-ck-kind", json!("path")),
        ("x-ck-bound", json!("raise_only")),
        ("x-ck-layers", json!(["project"])),
    ] {
        for location in ["additionalProperties", "optional", "patternProperties"] {
            let mut field = json!({"type": "object", "x-ck-fleet": true,
                "properties": {"daily": {"type": "integer"}}});
            let restricted = match location {
                "additionalProperties" => &mut field["additionalProperties"],
                "optional" => &mut field["properties"]["optional"],
                _ => {
                    field["patternProperties"] = json!({"^template$": {}});
                    &mut field["patternProperties"]["^template$"]
                }
            };
            *restricted = json!({"type": "string"});
            let control = field.clone();
            let restricted = match location {
                "additionalProperties" => &mut field["additionalProperties"],
                "optional" => &mut field["properties"]["optional"],
                _ => &mut field["patternProperties"]["^template$"],
            };
            restricted[attribute] = forbidden.clone();
            let full = set("/unit", json!({"daily": 12}));
            refuses(unit(field), &full);
            admits(unit(control), &full);
        }
    }
}

#[test]
fn opaque_json_is_not_opened_into_the_one_of_branch_and_constants_take_precedence() {
    let mut opaque = unit(json!({"x-ck-kind": "json", "x-ck-fleet": true, "oneOf": [
        {"type": "boolean"}, {"type": "object", "properties": {"nested": {"type": "number"}}}
    ]}));
    admits(opaque.clone(), &set("/unit", json!({"nested": 12.5})));
    admits(opaque.clone(), &set("/unit", json!(true)));
    refuses(opaque.clone(), &set("/unit", json!({"nested": "12.5"})));
    opaque["properties"]["unit"]
        .as_object_mut()
        .unwrap()
        .remove("x-ck-fleet");
    opaque["properties"]["unit"]["oneOf"][1]["properties"]["nested"]["x-ck-fleet"] = json!(true);
    refuses(opaque, &set("/unit/nested", json!(12.5)));

    let constants = unit(json!({"x-ck-fleet": true, "oneOf": [
        {"const": 0}, {"const": {"nested": 12.5}}
    ]}));
    admits(constants.clone(), &set("/unit", json!({"nested": 12.5})));
    refuses(constants, &set("/unit", json!({"nested": 13})));

    let mut duplicate_constants = unit(json!({"x-ck-fleet": true, "oneOf": [
        {"const": 12}, {"const": 12.0}
    ]}));
    let twelve = set("/unit", json!(12));
    refuses(duplicate_constants.clone(), &twelve);
    duplicate_constants["properties"]["unit"]["oneOf"][1]["const"] = json!(13.0);
    admits(duplicate_constants, &twelve);
}

#[test]
fn a_sole_one_of_object_branch_exposes_its_named_children_without_erasing_restrictions() {
    let mut raw = unit(json!({"x-ck-layers": ["user"], "oneOf": [
        {"type": "boolean"}, {"type": "object", "x-ck-layers": ["user"], "properties": {
            "nested": {"type": "integer", "x-ck-fleet": true}
        }}
    ]}));
    let nested = set("/unit/nested", json!(12));
    admits(raw.clone(), &nested);
    raw["properties"]["unit"]["x-ck-layers"] = json!(["project"]);
    refuses(raw, &nested);

    let mut group = unit(json!({"oneOf": [{"type": "object", "x-ck-fleet": true,
        "properties": {"nested": {"type": "integer", "maximum": 12}}}]}));
    let full = set("/unit", json!({"nested": 12}));
    admits(group.clone(), &full);
    group["properties"]["unit"]["properties"] =
        json!({"nested": {"type": "integer", "maximum": 10}});
    refuses(group, &full);

    let mut closed_branch = unit(json!({"x-ck-fleet": true,
        "properties": {"nested": {"type": "integer"}},
        "oneOf": [{"type": "object", "additionalProperties": false}]
    }));
    refuses(closed_branch.clone(), &full);
    closed_branch["properties"]["unit"]["oneOf"][0]["additionalProperties"] = json!(true);
    admits(closed_branch, &full);

    let mut closed_outer = unit(json!({"x-ck-fleet": true, "additionalProperties": false,
        "oneOf": [{"type": "object", "properties": {"nested": {"type": "integer"}}}]
    }));
    refuses(closed_outer.clone(), &full);
    closed_outer["properties"]["unit"]["additionalProperties"] = json!(true);
    admits(closed_outer, &full);
}

#[test]
fn unsupported_compositions_and_references_are_refused_only_on_relevant_rules() {
    let full = set("/unit", json!({"nested": 12}));
    let mut raw = unit(json!({"type": "object", "x-ck-fleet": true, "properties": {
        "nested": {"type": "integer", "allOf": [{"x-ck-bound": "raise_only"}]}
    }}));
    refuses(raw.clone(), &full);
    raw["properties"]["unit"]["properties"]["nested"] = json!({"type": "integer"});
    // Neither an unused definition nor a reference on an unrelated setting
    // determines whether this unit is eligible.
    raw["$defs"] = json!({"bound": {"x-ck-bound": "raise_only"}});
    raw["properties"]["unrelated"] = json!({"$ref": "#/$defs/bound"});
    admits(raw.clone(), &full);
    raw["properties"]["unit"]["properties"]["nested"]["$ref"] = json!("#/$defs/bound");
    refuses(raw, &full);

    let ambiguous = unit(json!({"oneOf": [
        {"type": "object", "properties": {"nested": {"type": "integer", "x-ck-fleet": true}}},
        {"type": "object"}
    ]}));
    refuses(ambiguous, &set("/unit/nested", json!(12)));
}

#[test]
fn canonical_wrapper_counts_towards_the_payload_byte_limit() {
    let raw = unit(json!({"type": "string", "x-ck-fleet": true}));
    let at = set("/unit", json!("a".repeat(65_526)));
    let above = set("/unit", json!("a".repeat(65_527)));
    assert_eq!(
        serde_json::to_vec(&json!({"set": "a".repeat(65_526)}))
            .unwrap()
            .len(),
        65_536
    );
    assert_eq!(
        serde_json::to_vec(&json!("a".repeat(65_527)))
            .unwrap()
            .len(),
        65_529
    );
    admits(raw.clone(), &at);
    refuses(raw, &above);
}

#[test]
fn the_payload_wrapper_counts_as_one_array_or_object_depth_level() {
    let raw = unit(json!({"x-ck-kind": "json", "x-ck-fleet": true}));
    let mut list = json!(0);
    let mut object = json!(0);
    for _ in 0..126 {
        list = Value::Array(vec![list]);
        object = Value::Object([("nested".into(), object)].into_iter().collect());
    }
    admits(raw.clone(), &set("/unit", list.clone()));
    admits(raw.clone(), &set("/unit", object.clone()));
    refuses(raw.clone(), &set("/unit", Value::Array(vec![list])));
    refuses(
        raw,
        &set(
            "/unit",
            Value::Object([("nested".into(), object)].into_iter().collect()),
        ),
    );
}

#[test]
fn nested_numbers_keep_their_values_and_must_be_in_the_safe_range() {
    let raw = unit(json!({"x-ck-kind": "json", "x-ck-fleet": true}));
    let safe_max = 9_007_199_254_740_991i64;
    let full = set(
        "/unit",
        json!({"nested": [0, -0.5, 12.5, safe_max, -safe_max]}),
    );
    admits(raw.clone(), &full);
    for above in [
        json!(safe_max + 1),
        json!(-safe_max - 1),
        json!(9_007_199_254_740_992.0),
    ] {
        refuses(raw.clone(), &set("/unit", json!({"nested": [above]})));
    }
}
