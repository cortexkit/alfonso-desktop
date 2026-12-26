//! Rule reasons and the order in which the settings pages surface them.

use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

use crate::wire::settings::{Field, FieldKind, JsonType, Schema};

use super::editing::{Draft, covers, join, split};
use super::{Visibility, form_sections, words};

/// A validation reason and where to draw it. A working copy counts once,
/// even when the reason belongs to a member or an item inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DraftIssue {
    pub path: String,
    pub reason: String,
}

/// Find a declared member before treating a name as belonging to a map.
pub fn named<'a>(field: &'a Field, name: &str) -> Option<&'a Field> {
    named_index(field, &join("", name)).map(|index| &field.children[index])
}

fn named_index(field: &Field, token: &str) -> Option<usize> {
    field
        .children
        .iter()
        .position(|child| child.pointer.strip_prefix(&field.pointer) == Some(token))
}

pub(super) fn members<'a>(field: &'a Field, name: &str) -> impl Iterator<Item = &'a Field> {
    let named = named(field, name);
    // A one-pattern map still has an entry schema if its key pattern can't be checked.
    let map_template = named.is_none()
        && field.additional_properties.is_none()
        && field.pattern_properties.len() == 1;
    let matched = field
        .pattern_properties
        .iter()
        .filter_map(move |(pattern, field)| {
            pattern_match(pattern, name)
                .unwrap_or(map_template)
                .then_some(field)
        });
    let mut matched = matched.peekable();
    let additional = (named.is_none() && matched.peek().is_none())
        .then_some(field.additional_properties.as_deref())
        .flatten();
    named.into_iter().chain(matched).chain(additional)
}

static PATTERNS: LazyLock<Mutex<BTreeMap<String, Option<regex::Regex>>>> =
    LazyLock::new(Mutex::default);

pub(super) fn matches_pattern(pattern: &str, value: &str) -> bool {
    pattern_match(pattern, value).unwrap_or(true)
}

pub(super) fn pattern_match(pattern: &str, value: &str) -> Option<bool> {
    let mut patterns = PATTERNS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    patterns
        .entry(pattern.into())
        .or_insert_with(|| match regex::Regex::new(pattern) {
            Ok(regex) => Some(regex),
            Err(error) => {
                crate::log_line!("config.schema: skipping unreadable pattern {pattern:?}: {error}");
                None
            }
        })
        .as_ref()
        .map(|regex| regex.is_match(value))
}

fn type_matches(kind: JsonType, value: &Value) -> bool {
    match kind {
        JsonType::Null => value.is_null(),
        JsonType::Boolean => value.is_boolean(),
        JsonType::Object => value.is_object(),
        JsonType::Array => value.is_array(),
        JsonType::Number => value.is_number(),
        JsonType::Integer => value.as_f64().is_some_and(|number| number.fract() == 0.),
        JsonType::String => value.is_string(),
    }
}

fn type_reason(kind: JsonType) -> &'static str {
    match kind {
        JsonType::Null => words::NULL,
        JsonType::Boolean => words::BOOLEAN,
        JsonType::Object => words::OBJECT,
        JsonType::Array => words::LIST,
        JsonType::Number => words::NUMBER,
        JsonType::Integer => words::INTEGER,
        JsonType::String => words::TEXT,
    }
}

/// Keep the declared title separate from the key used in the validation
/// message. An Add dialog can name a field, but never a raw schema key.
pub(super) fn missing_member<'a>(
    field: &'a Field,
    value: &Value,
) -> Option<(String, Option<&'a str>)> {
    let object = value.as_object()?;
    let missing = field
        .required_properties
        .iter()
        .find(|name| !object.contains_key(*name))?;
    let title = named(field, missing).and_then(|field| field.title.as_deref());
    let label = title.unwrap_or(missing);
    let (before, after) = words::REQUIRED_MEMBER;
    Some((format!("{before}{label}{after}"), title))
}

pub(super) fn own_rule(field: &Field, value: &Value) -> Option<String> {
    if let Some(types) = &field.declared_types
        && !types.iter().any(|kind| type_matches(*kind, value))
    {
        return Some(if value.is_null() {
            words::NULL.into()
        } else {
            type_reason(*types.first()?).into()
        });
    }
    if !field.choices.is_empty() && !field.choices.contains(value) {
        return Some(words::ENUM.into());
    }
    if let Some(number) = value.as_f64() {
        // Bounds are written with digit groups, as the box beside them
        // writes the number typed ("Must be at most 2,000,000."), and in
        // the setting's unit where it has one ("Must be at most 1 d.").
        let grouped = |bound: f64| super::units::bound(field, bound);
        if let Some(min) = field.minimum.filter(|min| number < *min) {
            return Some(words::minimum(grouped(min)));
        }
        if let Some(max) = field.maximum.filter(|max| number > *max) {
            return Some(words::maximum(grouped(max)));
        }
        if let Some(min) = field.exclusive_minimum.filter(|min| number <= *min) {
            return Some(words::exclusive_minimum(grouped(min)));
        }
        if let Some(max) = field.exclusive_maximum.filter(|max| number >= *max) {
            return Some(words::exclusive_maximum(grouped(max)));
        }
    }
    if let Some(text) = value.as_str() {
        let length = text.chars().count();
        if let Some(min) = field.min_length.filter(|min| length < *min) {
            return Some(words::min_length(min));
        }
        if let Some(max) = field.max_length.filter(|max| length > *max) {
            return Some(words::max_length(max));
        }
        if let Some(pattern) = field.pattern.as_deref()
            && !matches_pattern(pattern, text)
        {
            // A duration's unit is part of its form, so its reason names
            // the units it takes.
            if field.ck_kind.as_deref() == Some("duration") {
                return Some(words::DURATION.into());
            }
            // The pattern itself means nothing to the person, so show the
            // form by the module's default where it has the form.
            return Some(
                match field
                    .default
                    .as_ref()
                    .and_then(Value::as_str)
                    .filter(|example| !example.is_empty() && matches_pattern(pattern, example))
                {
                    Some(example) => words::pattern_such_as(example),
                    None => words::PATTERN.into(),
                },
            );
        }
    }
    if let Some(list) = value.as_array() {
        if let Some(min) = field.min_items.filter(|min| list.len() < *min) {
            return Some(words::min_items(min));
        }
        if let Some(max) = field.max_items.filter(|max| list.len() > *max) {
            return Some(words::max_items(max));
        }
    }
    missing_member(field, value).map(|(message, _)| message)
}

/// Whether `value` is of a kind the setting's control takes: its declared
/// type, and one of its choices where it has any. A value that isn't is
/// never drawn in that control, where a switch would read it as Off.
pub(super) fn takes(field: &Field, value: &Value) -> bool {
    let kind = match &field.declared_types {
        Some(types) => types.iter().any(|kind| type_matches(*kind, value)),
        None => match &field.kind {
            FieldKind::Boolean => value.is_boolean(),
            FieldKind::Integer => type_matches(JsonType::Integer, value),
            FieldKind::Number => value.is_number(),
            FieldKind::String => value.is_string(),
            FieldKind::Array => value.is_array(),
            FieldKind::Object => value.is_object(),
            _ => !value.is_object() && !value.is_array(),
        },
    };
    kind && (field.choices.is_empty() || field.choices.contains(value))
}

/// Whether `reason`, given for a number typed into the setting `field`,
/// is a bound the number breaks rather than text that isn't a number.
pub(super) fn bound_reason(field: &Field, reason: &str) -> bool {
    matches!(field.kind, FieldKind::Integer | FieldKind::Number)
        && [
            field.minimum,
            field.maximum,
            field.exclusive_minimum,
            field.exclusive_maximum,
        ]
        .iter()
        .any(Option::is_some)
        && ![words::INTEGER, words::NUMBER, words::NULL, words::ENUM].contains(&reason)
        && !super::units::misread(field, reason)
        && !crate::typed_number::asks_for_point(reason)
}

/// The first rule a complete candidate breaks, including nested values.
pub fn validate(field: &Field, value: &Value, path: &str) -> Option<DraftIssue> {
    if let Some(reason) = own_rule(field, value) {
        return Some(DraftIssue {
            path: path.into(),
            reason,
        });
    }
    if let Some(list) = value.as_array()
        && let Some(item) = field.items.as_deref()
    {
        return list
            .iter()
            .enumerate()
            .find_map(|(i, v)| validate(item, v, &join(path, &i.to_string())));
    }
    if let Some(object) = value.as_object() {
        let mut entries: Vec<_> = object.iter().collect();
        // Named rows show above a map's dynamic keys.
        entries.sort_by_cached_key(|(name, _)| {
            named_index(field, &join("", name)).unwrap_or(usize::MAX)
        });
        return entries.into_iter().find_map(|(name, v)| {
            members(field, name).find_map(|child| validate(child, v, &join(path, name)))
        });
    }
    None
}

/// A fix names the group to open and the row to focus, including a nested entry or item.
#[derive(Debug, PartialEq, Eq)]
pub struct FixTarget<'a> {
    pub group: String,
    pub issue: &'a DraftIssue,
}

/// One target per invalid field or working copy, in the order the pages show them.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Fixes<'a> {
    pub targets: Vec<FixTarget<'a>>,
    count: usize,
}

impl<'a> Fixes<'a> {
    pub fn first(&self) -> Option<&FixTarget<'a>> {
        self.targets.first()
    }

    pub fn notice(&self) -> Option<String> {
        (self.count != 0).then(|| words::fix_count(self.count))
    }

    /// Includes errors whose fields cannot be focused or named now.
    pub fn count(&self) -> usize {
        self.count
    }

    pub fn marks(&self, group: &str) -> bool {
        self.targets.iter().any(|target| target.group == group)
    }
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum ChildOrder {
    Named(usize),
    Item(usize),
    Key(String),
}

fn child_order(mut field: Option<&Field>, mut tail: &str) -> Vec<ChildOrder> {
    let mut order = Vec::new();
    while let Some((token, name, rest)) = split(tail) {
        let child = if let Some(field) = field {
            if field.kind == FieldKind::Array
                && let Ok(index) = name.parse::<usize>()
            {
                order.push(ChildOrder::Item(index));
                field.items.as_deref()
            } else if let Some(index) = named_index(field, token) {
                order.push(ChildOrder::Named(index));
                Some(&field.children[index])
            } else {
                order.push(ChildOrder::Key(name.clone()));
                members(field, &name).next()
            }
        } else {
            order.push(ChildOrder::Key(name));
            None
        };
        tail = rest;
        field = child;
    }
    order
}

pub fn fixes<'a>(schema: &Schema, draft: &'a Draft) -> Fixes<'a> {
    fixes_where(schema, draft, |_| true)
}

/// A visible page counts all its invalid inputs, but targets only the
/// fields the person can still reach.
pub fn fixes_visible<'a>(schema: &Schema, draft: &'a Draft, visibility: Visibility) -> Fixes<'a> {
    let Some(projected) = visibility
        .schema(schema)
        .filter(|schema| !schema.fields.is_empty())
    else {
        return Fixes::default();
    };
    fixes_where(&projected, draft, |path| {
        visibility.edit_allowed(&schema.module_id, path)
    })
}

fn fixes_where<'a>(schema: &Schema, draft: &'a Draft, allows: impl Fn(&str) -> bool) -> Fixes<'a> {
    let sections = form_sections(&schema.fields);
    let rank = |path: &str| {
        for (page, section) in sections.iter().enumerate() {
            if path == section.key {
                return (page, 0, Vec::new());
            }
            for (row, field) in section.fields.iter().enumerate() {
                if covers(&field.pointer, path) {
                    return (
                        page,
                        row + 1,
                        child_order(Some(field), &path[field.pointer.len()..]),
                    );
                }
            }
        }
        (sections.len(), 0, child_order(None, path))
    };
    let mut issues: Vec<_> = draft
        .issues()
        .iter()
        .filter(|(path, issue)| allows(path) && allows(&issue.path))
        .map(|(_, issue)| (rank(&issue.path), issue))
        .collect();
    issues.sort_by(|(a, _), (b, _)| a.cmp(b));
    Fixes {
        count: draft.issues().len(),
        targets: issues
            .into_iter()
            .map(|((page, _, _), issue)| FixTarget {
                group: sections
                    .get(page)
                    .map_or_else(String::new, |section| section.key.clone()),
                issue,
            })
            .collect(),
    }
}

#[cfg(test)]
pub(super) mod test_data {
    use serde_json::json;

    use super::*;
    use crate::panes::settings::levels::{Half, Reads, test_data as reply};
    use crate::panes::settings::state::SettingsState;
    use crate::wire::settings::{DraftKey, Level, decode_schema};

    pub fn schema(properties: Value) -> Schema {
        decode_schema(
            &serde_json::to_vec(&json!({
                "module_id": "demo", "schema_digest": "test-schema",
                "schema": {"type": "object", "properties": properties}
            }))
            .unwrap(),
        )
        .unwrap()
    }

    pub fn project(
        properties: Value,
        here: Value,
        shown: Value,
        above: Value,
        above_sources: Value,
    ) -> (SettingsState, Reads, DraftKey) {
        let key = DraftKey::new("demo", Level::Project("test-project".into()));
        let mut state = SettingsState::default();
        state.schemas.insert("demo".into(), Ok(schema(properties)));
        let mut reads = Reads::default();
        let read = reads.begin(key.clone(), None, &[], 0).unwrap();
        let mut shown = reply::show(&read, Half::Shown, 3, shown, json!({}));
        reply::layer(&mut shown, "project", None, Some("test-project"), here);
        let above = reply::show(&read, Half::Above, 3, above, above_sources);
        assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
        assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
        assert!(reads.pair(&state, &key).is_some());
        (state, reads, key)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::panes::settings::{
        review::{LevelReview, Waiting},
        setup,
    };
    use crate::wire::settings::EditAction;

    #[test]
    fn validation_reports_each_rule_on_the_actual_value() {
        let cases = [
            (
                json!({"type":"integer"}),
                json!(1.1),
                "Must be a whole number.",
            ),
            (json!({"type":"number"}), json!("10"), "Must be a number."),
            (json!({"type":"string"}), json!(3), "Must be text."),
            (
                json!({"type":"boolean"}),
                json!(1),
                "Must be true or false.",
            ),
            (
                json!({"type":"object"}),
                json!(2),
                "Must be a group of named values.",
            ),
            (json!({"type":"array"}), json!(2), "Must be a list."),
            (json!({"type":"string"}), Value::Null, "Can't be empty."),
            (json!({"minimum":3}), json!(2), "Must be at least 3."),
            (json!({"maximum":3}), json!(4), "Must be at most 3."),
            (
                json!({"exclusiveMinimum":3}),
                json!(3),
                "Must be more than 3.",
            ),
            (
                json!({"exclusiveMaximum":3}),
                json!(3),
                "Must be less than 3.",
            ),
            (
                json!({"minLength":2}),
                json!("e"),
                "Must be at least 2 characters.",
            ),
            (
                json!({"maxLength":1}),
                json!("e\u{301}"),
                "Must be at most 1 character.",
            ),
            (
                json!({"pattern":"^text$"}),
                json!(" text "),
                "Not in the form this setting takes.",
            ),
            (
                json!({"enum":["text"]}),
                json!(" text"),
                "Pick one of the choices.",
            ),
            (json!({"minItems":1}), json!([]), "Needs at least 1 item."),
            (
                json!({"maxItems":1}),
                json!([1, 2]),
                "Holds at most 1 item.",
            ),
            (
                json!({"type":"object", "required":["name"], "properties":{"name":{"title":"A name"}}}),
                json!({}),
                "A name is missing.",
            ),
        ];
        for (rule, value, reason) in cases {
            let schema = test_data::schema(json!({"setting": rule}));
            assert_eq!(
                validate(&schema.fields[0], &value, "/setting"),
                Some(DraftIssue {
                    path: "/setting".into(),
                    reason: reason.into()
                }),
                "{rule}: {value}"
            );
        }
        for (rule, value) in [
            (json!({"minLength":2,"maxLength":2}), json!("e\u{301}")),
            (json!({"pattern":"text"}), json!(" a text value ")),
            (json!({"pattern":"["}), json!("anything")),
            (json!({"type":["null","integer"]}), Value::Null),
            (json!({"minimum":3,"maximum":3}), json!(3)),
        ] {
            let schema = test_data::schema(json!({"setting":rule}));
            assert!(
                validate(&schema.fields[0], &value, "/setting").is_none(),
                "{rule}"
            );
        }
    }

    /// A duration's unit is part of its form: one typed without a unit
    /// or with another says which units it takes, as it is typed.
    #[test]
    fn a_duration_says_which_units_it_takes() {
        let schema = test_data::schema(json!({"wait": {
            "type":"string", "pattern":"^\\+?[0-9]+[smh]$", "x-ck-kind":"duration",
            "default":"3600s"
        }}));
        let field = &schema.fields[0];
        for typed in ["90", "5 min", "2d", "1.5h"] {
            assert_eq!(
                own_rule(field, &json!(typed)).as_deref(),
                Some("Use a whole number of seconds, minutes or hours, such as 90s, 15m or 2h."),
                "{typed}"
            );
        }
        for typed in ["90s", "15m", "+2h"] {
            assert_eq!(own_rule(field, &json!(typed)), None, "{typed}");
        }
    }

    /// A control takes only values of its own kind, and one of its choices
    /// where it has any; a broken bound is told from text that isn't a
    /// number.
    #[test]
    fn a_control_takes_only_values_of_its_kind_and_bounds_are_told_apart() {
        let schema = test_data::schema(json!({
            "on": {"type":"boolean"},
            "count": {"type":"integer", "minimum": 1},
            "mode": {"type":"string", "enum":["a","b"]},
            "either": {"type":["string","integer"]}
        }));
        let field = |name: &str| {
            schema
                .fields
                .iter()
                .find(|field| field.pointer == format!("/{name}"))
                .unwrap()
        };
        assert!(takes(field("on"), &json!(false)));
        assert!(!takes(field("on"), &json!("false")));
        assert!(takes(field("count"), &json!(3)));
        assert!(!takes(field("count"), &json!(2.5)));
        assert!(takes(field("mode"), &json!("b")));
        assert!(!takes(field("mode"), &json!("c")));
        assert!(takes(field("either"), &json!("x")) && takes(field("either"), &json!(4)));
        assert!(!takes(field("either"), &json!(true)));
        assert!(bound_reason(field("count"), &words::minimum(1)));
        assert!(!bound_reason(field("count"), words::INTEGER));
        assert!(!bound_reason(field("mode"), words::ENUM));
    }

    #[test]
    fn validation_reports_nested_reasons_in_named_row_order_and_ignores_broken_patterns() {
        let schema = test_data::schema(json!({"object": {
            "type":"object", "properties":{
                "a":{"type":"boolean", "x-ck-order":1},
                "z/x":{"type":"array", "items":{"type":"string"}, "x-ck-order":0}
            },
            "patternProperties":{"[":{"type":"integer"}}
        }}));
        let field = &schema.fields[0];
        let invalid = json!({"a":2, "z/x":[4]});
        assert_eq!(
            validate(field, &invalid, "/object"),
            Some(DraftIssue {
                path: "/object/z~1x/0".into(),
                reason: "Must be text.".into()
            })
        );
        assert_eq!(
            validate(field, &json!({"a":true,"z/x":["text"]}), "/object"),
            None
        );
        assert_eq!(
            validate(field, &json!({"entry":"text"}), "/object"),
            Some(DraftIssue {
                path: "/object/entry".into(),
                reason: "Must be a whole number.".into()
            })
        );
    }

    #[test]
    fn validation_checks_required_on_the_object_enclosing_invalid_text() {
        let properties = json!({"group":{"type":"object","properties":{
            "object":{"type":"object","required":["required"],"properties":{
                "touched":{"type":"integer"},
                "required":{"type":"string","title":"Required member"}
            }}
        }}});
        let (mut state, _, key) = test_data::project(
            properties,
            json!({}),
            json!({"group":{"object":{"touched":2}}}),
            json!({}),
            json!({}),
        );
        let mut forms = state.draft_forms(&key).unwrap();
        assert!(forms.type_value("/group/object/touched", "not a number"));
        let draft = forms.draft();
        assert!(draft.held().is_empty());
        assert_eq!(
            draft
                .issues()
                .get("/group/object")
                .map(|issue| issue.reason.as_str()),
            Some("Required member is missing."),
            "the touched object must be checked even when no edit is held"
        );
    }

    #[test]
    fn validation_fixes_follow_pages_rows_and_entries_and_guard_keyboard_review() {
        let (mut state, reads, key) = test_data::project(
            json!({
                "group": {"type":"object","x-ck-order":0,"x-ck-setup":{
                    "feature":"group", "order":0, "recommended":{"/group/enabled":true}}, "properties":{
                    "enabled":{"type":"boolean"},
                    "last":{"type":"string","minLength":2,"x-ck-order":2},
                    "first":{"type":"string","minLength":2,"x-ck-order":1},
                    "map":{"type":"object","x-ck-order":3,"additionalProperties":{
                        "type":"string","minLength":2}},
                    "untouched":{"type":"string","minLength":20}
                }},
                "general":{"type":"string","minLength":2},
                "keep":{"type":"boolean"}
            }),
            json!({}),
            json!({"group":{"enabled":false,"map":{"a/b":"ok","z":"ok"},"untouched":"x"}}),
            json!({}),
            json!({}),
        );
        let mut forms = state.draft_forms(&key).unwrap();
        assert!(forms.type_value("/group/first", "good"));
        assert!(
            state.draft_plan_inputs(&key).is_some(),
            "untouched sibling must not block"
        );
        let mut forms = state.draft_forms(&key).unwrap();
        for path in [
            "/group/map/z",
            "/group/last",
            "/group/map/a~1b",
            "/group/first",
            "/general",
        ] {
            assert!(forms.type_value(path, "x"), "{path}");
        }
        assert!(forms.stage("/keep", EditAction::Set(json!(true))));
        let draft = &state.drafts[&key];
        let schema = state.schemas["demo"].as_ref().unwrap();
        let fixes = fixes(schema, draft);
        assert_eq!(fixes.notice().as_deref(), Some("Fix 5 settings to review."));
        assert!(fixes.marks("/group"));
        assert_eq!(
            fixes
                .targets
                .iter()
                .map(|t| t.issue.path.as_str())
                .collect::<Vec<_>>(),
            [
                "/general",
                "/group/first",
                "/group/last",
                "/group/map/a~1b",
                "/group/map/z"
            ]
        );
        let mut review = LevelReview::default();
        assert!(matches!(
            review.begin(
                &state,
                &reads,
                &key,
                crate::panes::settings::review::Owner(1)
            ),
            Err(Waiting::Invalid(5))
        ));

        assert!(
            state
                .draft_forms(&key)
                .unwrap()
                .type_value("/general", "valid")
        );
        let draft = &state.drafts[&key];
        let schema = state.schemas["demo"].as_ref().unwrap();
        let fixes = super::fixes(schema, draft);
        let feature = setup::group_features(&schema.fields).next().unwrap();
        let mut fold = setup::FeatureFold::default();
        fold.enter(&feature, &feature.switch(&state, &reads, &key));
        assert!(fold.folded);
        assert_eq!(fixes.first().unwrap().group, feature.group);
        let before = draft.clone();
        fold.reveal();
        assert!(!fold.folded);
        assert_eq!(state.drafts[&key], before);
    }
}
