use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value, json};
use subc_control::config::{ConfigEdit, FLEET_LAYER};

use crate::wire::setting_status::expected_payload;
use crate::wire::settings::{
    Edit, EditAction, Field, FieldKind, JsonType, Schema, ShowPair, decode_schema,
};

use super::super::{
    editing::{join, split},
    validation::{named, pattern_match, validate},
};
use super::coverage::{FrozenUnit, Unit, checked_units};

/// Checks static eligibility for one whole fleet setting. This does not read,
/// plan, approve or dispatch an edit.
pub fn admit_edit(schema: &Schema, edit: &Edit) -> Option<ConfigEdit> {
    check_edit(schema, edit)?;
    Some(edit.config_edit())
}

/// Checks one fleet edit and its user-level read pair. The generation is the
/// base for planning, not an authorization to publish or proof of read currency.
pub fn admit_with_pair(schema: &Schema, edit: &Edit, pair: &ShowPair) -> Option<(ConfigEdit, u64)> {
    let (rule, tail) = check_edit(schema, edit)?;
    let rule = rule.named_at(tail)?;
    checked_units(pair, &schema.module_id, &edit.path, rule)?;
    Some((edit.config_edit(), pair.shown.base_generation))
}

/// Retain the facts for the field marked for fleet sharing. Unrelated settings
/// and declarations do not describe the edit this review can publish.
#[derive(PartialEq)]
pub(super) struct FrozenPair {
    pub(super) base_generation: u64,
    shown: FrozenUnit,
    above: FrozenUnit,
    unit: Value,
    ancestor_layers: Vec<Option<Value>>,
    patterns: Vec<BTreeMap<String, Value>>,
}

impl FrozenPair {
    pub(super) fn new(schema: &Schema, edit: &Edit, pair: &ShowPair) -> Option<Self> {
        let checked = ReviewedPair::read(schema, edit, pair)?;
        Some(Self {
            base_generation: pair.shown.base_generation,
            shown: checked.shown.freeze(),
            above: checked.above.freeze(),
            unit: checked.unit.clone(),
            ancestor_layers: checked
                .ancestor_layers
                .into_iter()
                .map(|layers| layers.cloned())
                .collect(),
            patterns: checked
                .patterns
                .into_iter()
                .map(|patterns| {
                    patterns
                        .into_iter()
                        .map(|(key, value)| (key.into(), value.clone()))
                        .collect()
                })
                .collect(),
        })
    }

    pub(super) fn matches(&self, schema: &Schema, edit: &Edit, pair: &ShowPair) -> bool {
        let Some(checked) = ReviewedPair::read(schema, edit, pair) else {
            return false;
        };
        self.shown.matches(&checked.shown)
            && self.above.matches(&checked.above)
            && &self.unit == checked.unit
            && self
                .ancestor_layers
                .iter()
                .map(Option::as_ref)
                .eq(checked.ancestor_layers)
            && self.patterns.len() == checked.patterns.len()
            && self
                .patterns
                .iter()
                .zip(checked.patterns)
                .all(|(frozen, current)| {
                    frozen
                        .iter()
                        .map(|(key, value)| (key.as_str(), value))
                        .eq(current)
                })
    }
}

struct ReviewedPair<'a> {
    shown: Unit<'a>,
    above: Unit<'a>,
    unit: &'a Value,
    ancestor_layers: Vec<Option<&'a Value>>,
    patterns: Vec<BTreeMap<&'a str, &'a Value>>,
}

impl<'a> ReviewedPair<'a> {
    fn read(schema: &'a Schema, edit: &Edit, pair: &'a ShowPair) -> Option<Self> {
        let (mut rule, mut tail) = check_edit(schema, edit)?;
        let (_, first, _) = split(&edit.path)?;
        let mut ancestor_layers = vec![schema.raw.get("x-ck-layers")];
        let mut patterns = vec![applicable_patterns(
            schema.raw.get("patternProperties"),
            &first,
        )?];
        while let Some((_, child, rest)) = split(tail) {
            let declaration = rule.declaration;
            ancestor_layers.push(declaration.raw.get("x-ck-layers"));
            ancestor_layers.push(
                declaration
                    .object_choice
                    .and_then(|choice| choice.object.get("x-ck-layers")),
            );
            patterns.push(applicable_patterns(
                declaration.get("patternProperties"),
                &child,
            )?);
            rule = rule.member(&child)??;
            tail = rest;
        }
        let (shown, above) = checked_units(pair, &schema.module_id, &edit.path, rule)?;
        Some(Self {
            shown,
            above,
            unit: rule.declaration.raw,
            ancestor_layers,
            patterns,
        })
    }
}

fn applicable_patterns<'a>(
    node: Option<&'a Value>,
    name: &str,
) -> Option<BTreeMap<&'a str, &'a Value>> {
    let mut matched = BTreeMap::new();
    for (pattern, declaration) in entries(node)? {
        if pattern_match(pattern, name)? {
            matched.insert(pattern.as_str(), declaration);
        }
    }
    Some(matched)
}

fn check_edit<'a, 'b>(schema: &'a Schema, edit: &'b Edit) -> Option<(Rule<'a>, &'b str)> {
    if edit.module_id.is_empty()
        || edit.module_id != schema.module_id
        || edit.layer != FLEET_LAYER
        || edit.project_id.is_some()
        || edit.workspace_id.is_some()
    {
        return None;
    }
    // Apply the wire limits before walking or copying the proposed value.
    expected_payload(&edit.action).ok()?;
    let value = match &edit.action {
        EditAction::Set(value) => Some(value),
        EditAction::Remove => None,
    };

    let root = schema.raw.as_object()?;
    check_keywords(root)?;
    if !allows_user(root)
        || !root.get("type").is_none_or(allows_object)
        || root.contains_key("const")
        || root.contains_key("enum")
        || root.contains_key("x-ck-fleet")
        || root.contains_key("oneOf")
        || root.contains_key("anyOf")
    {
        return None;
    }
    let (token, name, tail) = split(&edit.path)?;
    if join("", &name) != token {
        return None;
    }
    let field = schema.fields.iter().find(|field| field.pointer == token)?;
    let declaration = root.get("properties")?.get(&name)?;
    let rule = Rule::new(declaration, field)?;
    rule.check_path(tail, value, true)?;

    // The settings decoder exposes only named properties from the schema root.
    // Decode each applicable root pattern as a field with the same decoder.
    for (pattern, declaration) in entries(root.get("patternProperties"))? {
        if pattern_match(pattern, &name)? {
            let field = decode_rule(declaration)?;
            Rule::new(declaration, &field)?.check_path(tail, value, false)?;
        }
    }
    Some((rule, tail))
}

fn decode_rule(raw: &Value) -> Option<Field> {
    let reply = json!({
        "module_id": "", "schema_digest": "",
        "schema": {"properties": {"rule": raw}}
    });
    let bytes = serde_json::to_vec(&reply).ok()?;
    decode_schema(&bytes).ok()?.fields.pop()
}

fn allows_object(types: &Value) -> bool {
    types == "object"
        || types.as_array().is_some_and(|types| {
            types.iter().all(Value::is_string) && types.iter().any(|kind| kind == "object")
        })
}

#[derive(Clone, Copy)]
pub(super) struct Rule<'a> {
    declaration: Declaration<'a>,
    field: &'a Field,
}

impl<'a> Rule<'a> {
    fn new(raw: &'a Value, field: &'a Field) -> Option<Self> {
        let declaration = Declaration::select(raw)?;
        if declaration
            .outer
            .is_some_and(|outer| outer.contains_key("type"))
            && field.declared_types.is_none()
        {
            return None;
        }
        Some(Self { declaration, field })
    }

    fn check_path(self, tail: &str, value: Option<&Value>, named_path: bool) -> Option<()> {
        if tail.is_empty() {
            self.check_tree(named_path)?;
            if let Some(value) = value {
                self.check_value(value)?;
            }
            return Some(());
        }
        self.declaration.check_annotations(false, None)?;
        // A child edit does not establish that the whole parent still has
        // one of its declared values, even if the child itself is valid.
        if self.declaration.get("const").is_some() || self.declaration.get("enum").is_some() {
            return None;
        }
        // A static child needs an object parent, not an opaque value or list.
        // When a pattern also matches the parent, follow its object rules too.
        if self.field.kind != FieldKind::Object
            || self
                .field
                .declared_types
                .as_ref()
                .is_some_and(|types| !types.contains(&JsonType::Object))
        {
            return None;
        }
        let (token, name, rest) = split(tail)?;
        if join("", &name) != token {
            return None;
        }
        let named = self.member(&name)?;
        let patterns = self.matching(&name)?;
        if named_path && named.is_none() {
            return None;
        }
        if let Some(rule) = named {
            rule.check_path(rest, value, named_path)?;
        }
        if named.is_none() && patterns.is_empty() {
            return self.additional()?.check_path(rest, value, false);
        }
        for rule in patterns {
            rule.check_path(rest, value, false)?;
        }
        Some(())
    }

    fn named_at(mut self, mut tail: &str) -> Option<Self> {
        while !tail.is_empty() {
            let (_, name, rest) = split(tail)?;
            self = self.member(&name)??;
            tail = rest;
        }
        Some(self)
    }

    pub(super) fn coverage_children(self, name: &str) -> Option<Vec<Self>> {
        let mut rules = self.matching(name)?;
        rules.extend(self.member(name)?);
        if rules.is_empty()
            && self
                .declaration
                .get("additionalProperties")
                .is_some_and(Value::is_object)
        {
            rules.push(self.additional()?);
        }
        Some(rules)
    }

    pub(super) fn opaque(self) -> bool {
        self.field.kind == FieldKind::Json
    }

    pub(super) fn default(self) -> Option<&'a Value> {
        self.field.default.as_ref()
    }

    fn check_tree(self, marked: bool) -> Option<()> {
        let declaration = self.declaration;
        declaration.check_annotations(marked, Some(self.field))?;
        if let Some(pattern) = &self.field.pattern {
            pattern_match(pattern, "")?;
        }
        for (name, _) in entries(declaration.get("properties"))? {
            self.member(name)??.check_tree(false)?;
        }
        for (pattern, raw) in entries(declaration.get("patternProperties"))? {
            pattern_match(pattern, "")?;
            Self::new(raw, self.field.pattern_properties.get(pattern)?)?.check_tree(false)?;
        }
        if let Some(raw) = declaration.get("items") {
            Self::new(raw, self.field.items.as_deref()?)?.check_tree(false)?;
        }
        if declaration
            .get("additionalProperties")
            .is_some_and(Value::is_object)
        {
            self.additional()?.check_tree(false)?;
        }
        if let Some(raw) = declaration.opaque_branch() {
            let field = decode_rule(raw)?;
            Rule::new(raw, &field)?.check_tree(false)?;
        }
        Some(())
    }

    fn check_value(self, value: &Value) -> Option<()> {
        if validate(self.field, value, &self.field.pointer).is_some() {
            return None;
        }
        self.check_coverage(value)
    }

    // The editor validator checks value rules, but does not check whether an
    // unmatched key is legal or whether a schema with no Field allows a value.
    fn check_coverage(self, value: &Value) -> Option<()> {
        let declaration = self.declaration;
        if !declaration.allows_value(value) {
            return None;
        }
        if let Some(object) = value.as_object() {
            if let Some(raw) = declaration.opaque_branch() {
                let field = decode_rule(raw)?;
                Rule::new(raw, &field)?.check_value(value)?;
            }
            for (name, value) in object {
                let named = self.member(name)?;
                let patterns = self.matching(name)?;
                if named.is_none() && patterns.is_empty() {
                    match declaration.get("additionalProperties") {
                        Some(raw) if raw.is_object() => self.additional()?.check_coverage(value)?,
                        Some(Value::Bool(true)) => (),
                        _ if declaration.closed() => return None,
                        _ => (),
                    }
                } else {
                    for rule in named.into_iter().chain(patterns) {
                        rule.check_coverage(value)?;
                    }
                }
            }
        }
        if let Some(list) = value.as_array()
            && let Some(raw) = declaration.get("items")
        {
            let rule = Self::new(raw, self.field.items.as_deref()?)?;
            for value in list {
                rule.check_coverage(value)?;
            }
        }
        Some(())
    }

    fn member(self, name: &str) -> Option<Option<Self>> {
        match self
            .declaration
            .get("properties")
            .and_then(|props| props.get(name))
        {
            Some(raw) => Some(Some(Self::new(raw, named(self.field, name)?)?)),
            None => Some(None),
        }
    }

    fn matching(self, name: &str) -> Option<Vec<Self>> {
        let mut rules = Vec::new();
        for (pattern, raw) in entries(self.declaration.get("patternProperties"))? {
            if pattern_match(pattern, name)? {
                rules.push(Self::new(raw, self.field.pattern_properties.get(pattern)?)?);
            }
        }
        Some(rules)
    }

    fn additional(self) -> Option<Self> {
        Self::new(
            self.declaration.get("additionalProperties")?,
            self.field.additional_properties.as_deref()?,
        )
    }
}

fn entries(node: Option<&Value>) -> Option<impl Iterator<Item = (&String, &Value)>> {
    let object = match node {
        Some(node) => Some(node.as_object()?),
        None => None,
    };
    Some(object.into_iter().flatten())
}

type Object = Map<String, Value>;

#[derive(Clone, Copy)]
struct Declaration<'a> {
    raw: &'a Value,
    outer: Option<&'a Object>,
    object_choice: Option<ObjectChoice<'a>>,
}

#[derive(Clone, Copy)]
struct ObjectChoice<'a> {
    branch: &'a Value,
    object: &'a Object,
    other: Option<&'a Object>,
    opaque: bool,
}

impl<'a> Declaration<'a> {
    fn select(raw: &'a Value) -> Option<Self> {
        let outer = raw.as_object();
        let mut declaration = Self {
            raw,
            outer,
            object_choice: None,
        };
        let Some(outer) = outer else {
            return raw.is_boolean().then_some(declaration);
        };
        check_keywords(outer)?;
        let one = outer.get("oneOf");
        let any = outer.get("anyOf");
        if one.is_some() && any.is_some() {
            return None;
        }
        let Some(branches) = one.or(any) else {
            return Some(declaration);
        };
        let branches = branches.as_array()?;
        if branches.is_empty() {
            return None;
        }
        let opaque = outer.get("x-ck-kind").and_then(Value::as_str) == Some("json");
        if branches.iter().all(|branch| branch.get("const").is_some()) {
            // The decoder keeps the choices but not extra branch constraints.
            // Equal wire values cannot be separate alternatives in a oneOf.
            let mut seen = HashSet::new();
            for branch in branches {
                let constant = branch.get("const")?;
                if !branch
                    .as_object()?
                    .keys()
                    .all(|key| choice_label(key) || key == "const")
                    || (one.is_some() && !seen.insert(serde_jcs::to_vec(constant).ok()?))
                {
                    return None;
                }
            }
            return Some(declaration);
        }
        one?;
        let mut object = None;
        let mut other = None;
        for branch in branches {
            let node = branch.as_object()?;
            check_keywords(node)?;
            if node.contains_key("oneOf") || node.contains_key("anyOf") {
                return None;
            }
            if node.get("type").and_then(Value::as_str) == Some("object")
                || node.contains_key("properties")
            {
                if object.replace((branch, node)).is_some() {
                    return None;
                }
            } else if !simple_alternative(node) || other.replace(node).is_some() {
                return None;
            }
        }
        let (branch, object) = object?;
        // The editor overlays the branch. Refuse an overlay that would erase
        // an outer restriction rather than treating the result as permission.
        if object.iter().any(|(key, value)| {
            !choice_label(key)
                && !matches!(key.as_str(), "type" | "x-ck-layers")
                && outer.get(key).is_some_and(|outer| outer != value)
        }) || (other.is_some() && object.get("type").and_then(Value::as_str) != Some("object"))
            || (object.contains_key("type")
                && object.get("type").and_then(Value::as_str) != Some("object"))
            || (restricts_additional(outer) && adds_members(outer, object))
            || ((restricts_additional(object)
                || object.get("unevaluatedProperties").and_then(Value::as_bool) == Some(false))
                && adds_members(object, outer))
        {
            return None;
        }
        declaration.object_choice = Some(ObjectChoice {
            branch,
            object,
            other,
            opaque,
        });
        Some(declaration)
    }

    fn get(self, keyword: &str) -> Option<&'a Value> {
        self.object_choice
            .filter(|choice| !choice.opaque)
            .and_then(|choice| choice.object.get(keyword))
            .or_else(|| self.outer?.get(keyword))
    }

    fn opaque_branch(self) -> Option<&'a Value> {
        self.object_choice
            .filter(|choice| choice.opaque)
            .map(|choice| choice.branch)
    }

    fn check_annotations(self, marked: bool, in_unit: Option<&Field>) -> Option<()> {
        // Inspect both sides of the editor's overlay, including annotations
        // on a branch that the opaque JSON editor would never show.
        for node in self
            .outer
            .into_iter()
            .chain(self.object_choice.map(|choice| choice.object))
        {
            if !allows_user(node)
                || in_unit.is_some_and(|field| {
                    !supported_bound(node, field)
                        || matches!(
                            node.get("x-ck-kind").and_then(Value::as_str),
                            Some("credential_ref" | "path")
                        )
                })
            {
                return None;
            }
        }
        match (marked, self.get("x-ck-fleet")) {
            (true, Some(Value::Bool(true))) => {
                // A mark on the object branch alone does not cover another
                // alternative, or a Remove of the entire setting.
                let outer_mark = self.outer.and_then(|node| node.get("x-ck-fleet"));
                (outer_mark == Some(&Value::Bool(true))
                    || self
                        .object_choice
                        .is_none_or(|choice| choice.other.is_none()))
                .then_some(())
            }
            (false, None) => Some(()),
            _ => None,
        }
    }

    fn allows_value(self, value: &Value) -> bool {
        self.raw.as_bool() != Some(false)
            && self.get("const").is_none_or(|constant| constant == value)
            && self.object_choice.is_none_or(|choice| {
                value.is_object()
                    || choice
                        .other
                        .is_some_and(|other| alternative_takes(other, value))
            })
    }

    fn closed(self) -> bool {
        ["unevaluatedProperties", "additionalProperties"]
            .into_iter()
            .any(|keyword| self.get(keyword).and_then(Value::as_bool) == Some(false))
    }
}

/// A bound limits overrides on this computer, not the signed shared value.
/// Only accept declarations whose comparison the daemon has defined.
fn supported_bound(node: &Object, field: &Field) -> bool {
    let Some(bound) = node.get("x-ck-bound") else {
        return true;
    };
    let kind = node.get("type").and_then(Value::as_str);
    match bound.as_str() {
        Some("subset_only") => {
            kind == Some("array")
                && matches!(
                    node.get("items")
                        .and_then(|item| item.get("type"))
                        .and_then(Value::as_str),
                    Some("string" | "boolean" | "integer" | "number")
                )
        }
        Some("raise_only" | "lower_only") => {
            let Some(order) = node.get("x-ck-ordering") else {
                return matches!(kind, Some("integer" | "number"));
            };
            let Some(order) = order.as_array() else {
                return false;
            };
            if order.is_empty() || order.iter().any(|v| v.is_array() || v.is_object()) {
                return false;
            }
            if field.choices.is_empty() {
                return kind == Some("boolean")
                    && order.len() == 2
                    && order.contains(&Value::Bool(true))
                    && order.contains(&Value::Bool(false));
            }
            let mut remaining: HashSet<_> = field.choices.iter().collect();
            remaining.len() == field.choices.len()
                && remaining.len() == order.len()
                && order.iter().all(|value| remaining.remove(value))
        }
        _ => false,
    }
}

fn allows_user(node: &Object) -> bool {
    node.get("x-ck-layers").is_none_or(|layers| {
        layers.as_array().is_some_and(|layers| {
            layers.iter().all(Value::is_string) && layers.iter().any(|layer| layer == "user")
        })
    })
}

fn choice_label(key: &str) -> bool {
    matches!(key, "title" | "description" | "$comment")
}

fn restricts_additional(node: &Object) -> bool {
    node.get("additionalProperties")
        .is_some_and(|rule| rule.as_bool() != Some(true))
}

fn adds_members(restricted: &Object, other: &Object) -> bool {
    // additionalProperties only sees member rules from its own declaration.
    ["properties", "patternProperties"]
        .into_iter()
        .any(|keyword| {
            other
                .get(keyword)
                .is_some_and(|rules| restricted.get(keyword) != Some(rules))
        })
}

fn simple_alternative(node: &Object) -> bool {
    if let Some(constant) = node.get("const") {
        !constant.is_object() && node.keys().all(|key| choice_label(key) || key == "const")
    } else {
        matches!(
            node.get("type").and_then(Value::as_str),
            Some("boolean" | "null")
        ) && node.keys().all(|key| choice_label(key) || key == "type")
    }
}

fn alternative_takes(node: &Object, value: &Value) -> bool {
    node.get("const").map_or_else(
        || match node.get("type").and_then(Value::as_str) {
            Some("boolean") => value.is_boolean(),
            Some("null") => value.is_null(),
            _ => false,
        },
        |constant| constant == value,
    )
}

fn check_keywords(node: &Object) -> Option<()> {
    // These rules are not represented by the settings fields or the coverage
    // walk. Do not ignore them on a declaration that has to authorize a write.
    if [
        "$ref",
        "$dynamicRef",
        "$recursiveRef",
        "allOf",
        "not",
        "if",
        "then",
        "else",
        "dependencies",
        "dependentSchemas",
        "dependentRequired",
        "propertyNames",
        "prefixItems",
        "additionalItems",
        "contains",
        "minContains",
        "maxContains",
        "minProperties",
        "maxProperties",
        "unevaluatedItems",
        "uniqueItems",
        "multipleOf",
    ]
    .into_iter()
    .any(|keyword| node.contains_key(keyword))
        || node
            .get("unevaluatedProperties")
            .is_some_and(|value| !value.is_boolean())
        || node
            .get("enum")
            .is_some_and(|value| value.as_array().is_none_or(Vec::is_empty))
        || ((node.contains_key("oneOf") || node.contains_key("anyOf")) && node.contains_key("enum"))
    {
        return None;
    }
    Some(())
}
