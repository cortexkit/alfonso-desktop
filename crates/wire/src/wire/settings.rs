//! Bodies for the daemon's channel-0 configuration gate, without transport or UI.
//! Effective values and review diffs come from the daemon, never a local merge.
//!
//! The app calls the gate through subc-client-rs's typed settings calls,
//! which decode each reply into subc-control's types. Those types are read
//! back here as the reply the daemon sent ([`modules_of`], [`show_of`] and
//! the others), so one decoder, pinned by Subconscious's tagged samples,
//! reads both a sample and a live reply.

use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Mutex,
};

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use serde_json::Value;
use subc_client_rs::{ConfigSchemaResponse, ConfigShowResponse};
use subc_control::config::{
    ConfigControlRequest, ConfigControlResponse, ConfigEdit, ConfigEditAction, ConfigModule,
    ConfigPlanView, ConfigWatchEvent, ConfigWatchResponse, Digest,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Adopted,
    Ungated,
    PendingProposal,
    FormattingOnly,
    WriteBackBehind,
    PendingActivation,
    FailedDelivery,
    NeedsRereview,
    Other(String),
}

impl<'de> Deserialize<'de> for Status {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Ok(match raw.as_str() {
            "adopted" => Self::Adopted,
            "ungated" => Self::Ungated,
            "pending_proposal" => Self::PendingProposal,
            "formatting_only" => Self::FormattingOnly,
            "write_back_behind" => Self::WriteBackBehind,
            "pending_activation" => Self::PendingActivation,
            "failed_delivery" => Self::FailedDelivery,
            "needs_rereview" => Self::NeedsRereview,
            _ => Self::Other(raw),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ModuleRow {
    pub module_id: String,
    pub display_name: Option<String>,
    pub gated: bool,
    pub schema_digest: Option<String>,
    pub status: Status,
    pub status_reason: Option<String>,
    pub approved_generation: Option<u64>,
    pub active_generation: Option<u64>,
    pub pending_plan: Option<String>,
    /// Why the module's settings file can't be read now, while it can't.
    pub file_error: Option<FileError>,
    /// The service can name an invalid setting without saying which rule it broke.
    pub view_problems: Option<Vec<ViewProblem>>,
    /// The project this row's settings file belongs to. A row without one is
    /// the module's own row, for the person's settings; a watch that asks
    /// for projects also sends one row per project that has a file.
    pub project_id: Option<String>,
    /// The workspace that project belongs to, where Subconscious knows it.
    pub workspace_id: Option<String>,
}

/// A problem with the effective settings need not name one particular file
/// or setting. Neither can be inferred from the project open in the app.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct ViewProblem {
    code: String,
    scope: Option<String>,
    rule: Option<String>,
    file: Option<String>,
    pointer: Option<String>,
}

impl ModuleRow {
    /// A wrong value and an unknown setting both give `value_invalid`.
    /// Use the rule from this same file and setting to tell them apart.
    pub fn unknown_user_setting(&self) -> Option<(&str, &str)> {
        let error = self.file_error.as_ref()?;
        if self.project_id.is_some() || error.layer.is_some() || error.code != "value_invalid" {
            return None;
        }
        let file = error.path.as_deref().filter(|s| !s.trim().is_empty())?;
        let pointer = error
            .pointer
            .as_deref()
            .filter(|s| s.starts_with('/') && s.len() > 1)?;
        self.view_problems
            .as_ref()?
            .iter()
            .any(|problem| {
                problem.scope.as_deref() == Some("user")
                    && problem.code == error.code
                    && problem.rule.as_deref() == Some("undeclared")
                    && problem.file.as_deref() == Some(file)
                    && problem.pointer.as_deref() == Some(pointer)
            })
            .then_some((file, pointer))
    }
}

/// A settings file Subconscious couldn't read, as it words it. The settings
/// last approved stay in effect meanwhile.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct FileError {
    pub code: String,
    pub message: String,
    /// For a project's row, whose file it is: `project` or `workspace`.
    /// Absent on a module's own row, from a Subconscious that doesn't say
    /// yet, and when the merged settings fail with no one file at fault.
    pub layer: Option<String>,
    /// That file's full path, under the same conditions.
    pub path: Option<String>,
    /// The setting's JSON pointer, absent for whole-file errors and from
    /// daemons that don't send it yet.
    pub pointer: Option<String>,
}

impl FileError {
    fn setting_pointer(&self, module: &str, project: &str) -> Option<&str> {
        self.pointer.as_deref().or_else(|| {
            // Before 0.56.3, the daemon only named the setting in its message.
            // Remove this fallback once every daemon sends the pointer.
            if !matches!(
                self.code.as_str(),
                "layer_forbidden" | "bound_violated" | "value_invalid"
            ) {
                return None;
            }
            let named = format!("{module}/{project}: ");
            let message = self.message.strip_prefix(&named).unwrap_or(&self.message);
            let path = message.split_once(' ').map_or(message, |(path, _)| path);
            path.starts_with('/').then_some(path)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modules {
    pub stamped: bool,
    /// One row per module, for the person's own settings.
    pub modules: Vec<ModuleRow>,
    /// One row per module and project whose settings file Subconscious
    /// reads, kept apart so a module is listed once. Empty unless the watch
    /// asked for projects.
    pub projects: Vec<ModuleRow>,
}

/// A bad row must not hide the other modules, but a missing list fails the read.
pub fn decode_modules(body: &[u8]) -> Result<Modules, serde_json::Error> {
    modules_from_value(&serde_json::from_slice(body)?)
}

fn modules_from_value(value: &Value) -> Result<Modules, serde_json::Error> {
    let stamped = member(value, "stamped")?;
    let rows: Vec<Value> = member(value, "modules")?;
    let (projects, modules) = rows
        .into_iter()
        .filter_map(|row| match serde_json::from_value::<ModuleRow>(row) {
            Ok(row) => Some(row),
            Err(error) => {
                crate::log_line!("config.modules: skipping unreadable row: {error}");
                None
            }
        })
        .partition(|row| row.project_id.is_some());
    Ok(Modules {
        stamped,
        modules,
        projects,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Schema {
    pub module_id: String,
    pub schema_digest: String,
    pub raw: Value,
    pub fields: Vec<Field>,
    /// What the daemon found this computer lacks for the module's settings
    /// when it answered. Empty when every need is met.
    pub dependencies: Vec<Dependency>,
}

/// One setting, group or choice value that needs something this computer
/// doesn't have, as the daemon resolves the module's `x-ck-requires` and
/// `x-ck-platforms` marks. The value the person set is kept either way.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Dependency {
    /// The setting's or group's pointer in the module's settings.
    pub path: String,
    /// The one value of a titled choice that is affected; absent when the
    /// whole setting or group is.
    pub value: Option<Value>,
    /// The capabilities it needs that nothing installed provides.
    #[serde(default)] // Absent when only the system is the reason.
    pub unmet_requires: Vec<String>,
    /// Whether the setting does nothing on this computer's system.
    #[serde(default)] // Absent when it applies here.
    pub not_on_this_system: bool,
    /// Modules that would provide what is missing, where the daemon names
    /// them.
    #[serde(default)] // Absent when the daemon names none; older daemons never do.
    pub provided_by: Vec<Provider>,
}

/// A module that would provide a capability a setting needs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Provider {
    pub module_id: String,
    /// The module's name for the person, where the daemon gives one.
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub pointer: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub kind: FieldKind,
    /// The validation rule is independent of the form, including opaque JSON.
    pub declared_types: Option<Vec<JsonType>>,
    pub default: Option<Value>,
    pub ck_kind: Option<String>,
    /// The unit a number setting's value is kept in, where the module marks
    /// it as a time, a size or a percentage ([`display_unit`]). None for
    /// any other setting, which shows its number as it is.
    pub unit: Option<Unit>,
    pub layers: Vec<String>,
    pub apply: Option<String>,
    pub required: bool,
    /// The section a setting names with `x-ck-section`: its title on the
    /// page and its identity, for settings that share it. None when the
    /// mark is absent, not text, or only spaces.
    pub section: Option<String>,
    pub order: Option<i64>,
    pub deprecated: bool,
    /// The closed set of values the setting takes: its `enum`, or the
    /// constants of a `oneOf` (or `anyOf`) whose every branch is one
    /// constant. Empty when the schema names no such set.
    pub choices: Vec<Value>,
    /// Each choice's name for the person, in the order of `choices`, where
    /// the module gives one: a constant branch's `title`. An `enum` names
    /// none, so this is empty for one.
    pub choice_titles: Vec<Option<String>>,
    /// Optional descriptions from constant branches, in the order of `choices`.
    /// An `enum` gives no descriptions.
    pub choice_descriptions: Vec<Option<String>>,
    /// What the setting has to do with models, where it is known by its
    /// place ([`Field::models`]).
    known_models: Option<Models>,
    pub pattern: Option<String>,
    pub minimum: Option<f64>,
    pub maximum: Option<f64>,
    pub exclusive_minimum: Option<f64>,
    pub exclusive_maximum: Option<f64>,
    pub min_length: Option<usize>,
    pub max_length: Option<usize>,
    pub min_items: Option<usize>,
    pub max_items: Option<usize>,
    /// JSON Schema's required member names, separate from the setup flag.
    pub required_properties: Vec<String>,
    pub children: Vec<Field>,
    /// A template: its pointer is empty and its children's pointers are
    /// relative to the item. The caller supplies the actual index.
    pub items: Option<Box<Field>>,
    /// A map-value template with relative pointers like `items`.
    /// Boolean flags are not value schemas for the map form.
    pub additional_properties: Option<Box<Field>>,
    /// Each key pattern keeps its own map-value template. The caller can
    /// distinguish a single pattern from several potentially overlapping ones.
    pub pattern_properties: BTreeMap<String, Field>,
    /// The module's `x-ck-*` annotations, including ones the app doesn't use.
    pub annotations: BTreeMap<String, Value>,
    /// The feature this group offers, if its schema declares one.
    pub setup: Option<Setup>,
}

/// A group feature (`x-ck-setup`) and the values proposed when it turns on.
/// Recommended values do not change the module’s defaults.
#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Setup {
    pub feature: String,
    pub order: i64,
    /// Each proposed value by its path from the schema's root.
    pub recommended: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FieldKind {
    Boolean,
    Integer,
    Number,
    String,
    Array,
    Object,
    /// One value that may be any of these scalar types (`boolean`,
    /// `integer`, `number`, `string`), as `"type": ["string", "number"]`
    /// declares; in schema order.
    Scalars(Vec<String>),
    /// One opaque JSON value (`"x-ck-kind": "json"`): a field that takes more
    /// than one shape, or holds free-form JSON. A higher layer replaces it
    /// whole, so the form edits it as one value.
    Json,
    Unknown(String),
}

/// The unit a number setting's value is kept in, as the module marks it:
/// `"x-ck-kind": "duration"` with an `x-ck-unit` of `ms`, `s`, `min`, `h`
/// or `d`; `"x-ck-kind": "bytes"` with `bytes`, `KiB`, `MiB` or `GiB`
/// (plain bytes when it names none); or `"x-ck-kind": "percent"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Milliseconds,
    Seconds,
    Minutes,
    Hours,
    Days,
    Bytes,
    Kibibytes,
    Mebibytes,
    Gibibytes,
    Percent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JsonType {
    Null,
    Boolean,
    Object,
    Array,
    Number,
    Integer,
    String,
}

/// A setting's value as the person reads it: text as it is, anything else
/// as JSON with each number written as the settings gate's digest covers it
/// (RFC 8785: ECMAScript's shortest round-trip form, so `1000`, `1.1`,
/// `0.000001`, `1e-7`, `1e+21`). The phone's approval cards print numbers
/// the same way, so both show the value that is approved.
pub fn displayed(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => json_text(other),
    }
}

fn json_text(value: &Value) -> String {
    match value {
        Value::Number(number) => match number.as_f64() {
            Some(_) if number.is_i64() || number.is_u64() => number.to_string(),
            Some(float) => es_number(float),
            None => number.to_string(),
        },
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(json_text).collect::<Vec<_>>().join(",")
        ),
        Value::Object(members) => format!(
            "{{{}}}",
            members
                .iter()
                .map(|(key, value)| format!("{}:{}", Value::from(key.as_str()), json_text(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        other => other.to_string(),
    }
}

/// A finite number as ECMAScript's `Number.prototype.toString` writes it.
/// Rust's `{:e}` already gives the shortest digits that read back as the
/// same number; this places the point and exponent as ECMAScript does.
fn es_number(number: f64) -> String {
    if number == 0.0 {
        return "0".into();
    }
    let sign = if number < 0.0 { "-" } else { "" };
    let written = format!("{:e}", number.abs());
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = digits.len() as i32;
    // Where the point falls after the first `point` digits.
    let point = exponent.parse::<i32>().unwrap_or(0) + 1;
    let body = if k <= point && point <= 21 {
        format!("{digits}{}", "0".repeat((point - k) as usize))
    } else if 0 < point && point <= 21 {
        format!(
            "{}.{}",
            &digits[..point as usize],
            &digits[point as usize..]
        )
    } else if -6 < point && point <= 0 {
        format!("0.{}{digits}", "0".repeat((-point) as usize))
    } else {
        let power = point - 1;
        let sign = if power < 0 { "-" } else { "+" };
        let lead = match digits.len() {
            1 => digits.clone(),
            _ => format!("{}.{}", &digits[..1], &digits[1..]),
        };
        format!("{lead}e{sign}{}", power.abs())
    };
    format!("{sign}{body}")
}

pub fn decode_schema(body: &[u8]) -> Result<Schema, serde_json::Error> {
    let reply: Value = serde_json::from_slice(body)?;
    let raw: Value = member(&reply, "schema")?;
    if !raw.is_object() {
        return Err(invalid("schema must be an object"));
    }
    let mut fields = properties(&raw, None)?;
    let module_id: String = member(&reply, "module_id")?;
    models::note_known(&module_id, &mut fields);
    Ok(Schema {
        module_id,
        schema_digest: member(&reply, "schema_digest")?,
        raw,
        fields,
        // Absent when every need is met, and from daemons older than the
        // dependency hints.
        dependencies: optional(&reply, "dependencies")?.unwrap_or_default(),
    })
}

fn properties(schema: &Value, parent: Option<&str>) -> Result<Vec<Field>, serde_json::Error> {
    let Some(properties) = schema.get("properties") else {
        return Ok(Vec::new()); // Leaf fields have no child properties.
    };
    let properties = properties
        .as_object()
        .ok_or_else(|| invalid("properties must be an object"))?;
    let mut fields = properties
        .iter()
        // A settings file's top-level `$schema` names the schema for text
        // editors that check the file. It is not a setting, so no page shows
        // it, whichever module declares it.
        .filter(|(name, _)| !(parent.is_none() && name.as_str() == "$schema"))
        .map(|(name, schema)| {
            let escaped = name.replace('~', "~0").replace('/', "~1");
            field(schema, format!("{}/{escaped}", parent.unwrap_or_default()))
        })
        .collect::<Result<Vec<_>, _>>()?;
    // Explicit order precedes unnumbered fields; ties retain schema order.
    fields.sort_by_key(|field| (field.order.is_none(), field.order));
    Ok(fields)
}

fn field(schema: &Value, pointer: String) -> Result<Field, serde_json::Error> {
    if !schema.is_object() && !schema.is_boolean() {
        return Err(invalid("field schema must be an object or boolean"));
    }
    let mut selected = schema.clone();
    let constants = constant_branches(schema);
    let kind = if schema.get("x-ck-kind").and_then(Value::as_str) == Some("json") {
        // Checked first: an opaque value written as true-or-an-object has one
        // object branch, which would otherwise open into its children.
        FieldKind::Json
    } else if let Some(constants) = &constants {
        // A closed set of values, each branch one constant: a choice of the
        // declared type, or of the type every constant shares.
        if schema.get("type").is_some() {
            typed_kind(schema)
        } else {
            constants_kind(constants.iter().map(|branch| &branch.value))
        }
    } else if let Some(branches) = schema.get("oneOf") {
        let branches = branches
            .as_array()
            .ok_or_else(|| invalid("oneOf must be an array"))?;
        let objects: Vec<_> = branches
            .iter()
            .filter(|branch| is_object_schema(branch))
            .collect();
        if let [object] = objects.as_slice() {
            // Branch annotations refine the outer field without losing its title/help.
            selected.as_object_mut().unwrap().extend(
                object
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(k, v)| (k.clone(), v.clone())),
            );
            FieldKind::Object
        } else {
            FieldKind::Unknown("oneOf".into())
        }
    } else if is_object_schema(schema) {
        FieldKind::Object
    } else {
        typed_kind(schema)
    };
    let mut choice_titles = Vec::new();
    let mut choice_descriptions = Vec::new();
    let choices = match constants {
        Some(constants) => constants
            .into_iter()
            .map(|branch| {
                choice_titles.push(branch.title);
                choice_descriptions.push(branch.description);
                branch.value
            })
            .collect(),
        None => optional(&selected, "enum")?.unwrap_or_default(),
    };
    let children = properties(&selected, Some(&pointer))?;
    let unit = display_unit(&selected, &kind);
    Ok(Field {
        pointer,
        title: optional(&selected, "title")?,
        description: optional(&selected, "description")?,
        kind,
        declared_types: declared_types(schema.get("type")),
        default: selected.get("default").cloned(),
        ck_kind: optional(&selected, "x-ck-kind")?,
        unit,
        // An absent annotation gives no restriction or choices, not an inferred value.
        layers: optional(&selected, "x-ck-layers")?.unwrap_or_default(),
        apply: optional(&selected, "x-ck-apply")?,
        required: optional(&selected, "x-ck-required")?.unwrap_or(false), // Only marked fields are required.
        // A section is named by plain words. Any other value, or words that
        // are only spaces, names none, so the setting stays under General
        // rather than failing the module's whole schema.
        section: selected
            .get("x-ck-section")
            .and_then(Value::as_str)
            .filter(|name| !name.trim().is_empty())
            .map(str::to_owned),
        order: optional(&selected, "x-ck-order")?,
        deprecated: optional(&selected, "deprecated")?.unwrap_or(false), // Only marked fields are deprecated.
        choices,
        choice_titles,
        choice_descriptions,
        known_models: None,
        pattern: optional(&selected, "pattern")?,
        minimum: optional(&selected, "minimum")?,
        maximum: optional(&selected, "maximum")?,
        exclusive_minimum: optional(&selected, "exclusiveMinimum")?,
        exclusive_maximum: optional(&selected, "exclusiveMaximum")?,
        min_length: optional(&selected, "minLength")?,
        max_length: optional(&selected, "maxLength")?,
        min_items: optional(&selected, "minItems")?,
        max_items: optional(&selected, "maxItems")?,
        required_properties: optional(&selected, "required")?.unwrap_or_default(),
        children,
        items: selected.get("items").map(template).transpose()?,
        additional_properties: selected
            .get("additionalProperties")
            .filter(|value| !value.is_boolean())
            .map(template)
            .transpose()?,
        pattern_properties: pattern_properties(&selected)?,
        annotations: selected
            .as_object()
            .into_iter()
            .flatten()
            .filter(|(key, _)| key.starts_with("x-ck-"))
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        // Only a section that offers a feature names one.
        setup: optional(&selected, "x-ck-setup")?,
    })
}

/// The unit a single number setting is kept in, from its display marks.
/// A mark on any other shape, or a unit this app doesn't know, gives none,
/// so the setting shows its plain number. A duration kept as text ("5s")
/// writes its unit itself and is a text setting, not one of these.
fn display_unit(schema: &Value, kind: &FieldKind) -> Option<Unit> {
    if !matches!(kind, FieldKind::Integer | FieldKind::Number) {
        return None;
    }
    let unit = schema.get("x-ck-unit");
    match schema.get("x-ck-kind")?.as_str()? {
        "duration" => match unit?.as_str()? {
            "ms" => Some(Unit::Milliseconds),
            "s" => Some(Unit::Seconds),
            "min" => Some(Unit::Minutes),
            "h" => Some(Unit::Hours),
            "d" => Some(Unit::Days),
            _ => None,
        },
        "bytes" => match unit.map(Value::as_str) {
            None | Some(Some("bytes")) => Some(Unit::Bytes),
            Some(Some("KiB")) => Some(Unit::Kibibytes),
            Some(Some("MiB")) => Some(Unit::Mebibytes),
            Some(Some("GiB")) => Some(Unit::Gibibytes),
            _ => None,
        },
        "percent" => Some(Unit::Percent),
        _ => None,
    }
}

/// The kind a schema's `type` names.
fn typed_kind(schema: &Value) -> FieldKind {
    match schema.get("type").and_then(Value::as_str) {
        Some("boolean") => FieldKind::Boolean,
        Some("integer") => FieldKind::Integer,
        Some("number") => FieldKind::Number,
        Some("string") => FieldKind::String,
        Some("array") => FieldKind::Array,
        Some(other) => FieldKind::Unknown(other.into()),
        None => match scalar_types(schema.get("type")) {
            Some(types) => FieldKind::Scalars(types),
            None => FieldKind::Unknown(
                schema
                    .get("type")
                    .map_or_else(|| "unspecified".into(), Value::to_string),
            ),
        },
    }
}

struct ConstantBranch {
    value: Value,
    title: Option<String>,
    description: Option<String>,
}

/// The values and labels of a `oneOf` (or `anyOf`) whose every branch is
/// one constant, such as `{"const": "ask", "title": "Ask me first"}`: the
/// closed set of values a module names this way. None when any branch is
/// something else, so a branch that takes free text keeps the field open.
fn constant_branches(schema: &Value) -> Option<Vec<ConstantBranch>> {
    let branches = schema
        .get("oneOf")
        .or_else(|| schema.get("anyOf"))?
        .as_array()?;
    if branches.is_empty() {
        return None;
    }
    branches
        .iter()
        .map(|branch| {
            let value = branch.get("const")?.clone();
            let title = branch
                .get("title")
                .and_then(Value::as_str)
                .filter(|title| !title.trim().is_empty())
                .map(str::to_owned);
            let description = branch.get("description").and_then(Value::as_str);
            Some(ConstantBranch {
                value,
                title,
                description: description.map(str::to_owned),
            })
        })
        .collect()
}

/// The kind of a set of constants with no declared type: the one scalar
/// type they all share, else one this app doesn't edit.
fn constants_kind<'a>(values: impl Iterator<Item = &'a Value>) -> FieldKind {
    let kinds: BTreeSet<&str> = values
        .map(|value| match value {
            Value::String(_) => "string",
            Value::Bool(_) => "boolean",
            Value::Number(number) if number.is_i64() || number.is_u64() => "integer",
            Value::Number(_) => "number",
            _ => "other",
        })
        .collect();
    match kinds.into_iter().collect::<Vec<_>>().as_slice() {
        ["string"] => FieldKind::String,
        ["integer"] => FieldKind::Integer,
        ["integer", "number"] | ["number"] => FieldKind::Number,
        ["boolean"] => FieldKind::Boolean,
        _ => FieldKind::Unknown("oneOf".into()),
    }
}

fn template(schema: &Value) -> Result<Box<Field>, serde_json::Error> {
    field(schema, String::new()).map(Box::new)
}

fn pattern_properties(schema: &Value) -> Result<BTreeMap<String, Field>, serde_json::Error> {
    let Some(patterns) = schema.get("patternProperties") else {
        return Ok(BTreeMap::new());
    };
    patterns
        .as_object()
        .ok_or_else(|| invalid("patternProperties must be an object"))?
        .iter()
        .map(|(pattern, schema)| Ok((pattern.clone(), field(schema, String::new())?)))
        .collect()
}

static UNKNOWN_JSON_TYPES: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

fn declared_types(declaration: Option<&Value>) -> Option<Vec<JsonType>> {
    let rule = declaration?;
    let declarations = rule
        .as_array()
        .map_or_else(|| std::slice::from_ref(rule), Vec::as_slice);
    let types: Vec<_> = declarations
        .iter()
        .filter_map(|value| {
            Some(match value.as_str()? {
                "null" => JsonType::Null,
                "boolean" => JsonType::Boolean,
                "object" => JsonType::Object,
                "array" => JsonType::Array,
                "number" => JsonType::Number,
                "integer" => JsonType::Integer,
                "string" => JsonType::String,
                unknown => {
                    if UNKNOWN_JSON_TYPES
                        .lock()
                        .is_ok_and(|mut seen| seen.insert(unknown.to_owned()))
                    {
                        crate::log_line!("config.schema: unrecognized JSON type {unknown:?}; not checking this type rule");
                    }
                    return None;
                }
            })
        })
        .collect();
    (!types.is_empty() && types.len() == declarations.len()).then_some(types)
}

/// The types of a `"type"` list that names only scalar types. A list naming
/// an object, an array or null is none: the settings format allows only
/// scalars there, and such a field shows as one this app can't edit.
fn scalar_types(types: Option<&Value>) -> Option<Vec<String>> {
    let types = types?.as_array()?;
    let names = types
        .iter()
        .map(|kind| {
            kind.as_str()
                .filter(|kind| matches!(*kind, "boolean" | "integer" | "number" | "string"))
                .map(str::to_string)
        })
        .collect::<Option<Vec<_>>>()?;
    (!names.is_empty()).then_some(names)
}

fn is_object_schema(schema: &Value) -> bool {
    schema.get("type").and_then(Value::as_str) == Some("object")
        || schema.get("properties").is_some()
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Show {
    pub module_id: String,
    pub project_id: Option<String>,
    pub through: Option<String>,
    pub base_generation: u64,
    pub effective: Value,
    pub sources: BTreeMap<String, String>,
    pub layers: Vec<Layer>,
    pub pending_plan: Option<String>,
    pub stamped: bool,
    /// Why the settings file can't be read now. The values shown are the
    /// ones last approved, which stay in effect until the file reads again.
    pub file_error: Option<FileError>,
    /// What the daemon found this computer lacks for these settings.
    #[serde(default)] // Absent when every need is met, and from older daemons.
    pub dependencies: Vec<Dependency>,
    /// What an update brought to these settings, or left as it was.
    // Absent when no update left a note, from older daemons, and from the
    // published reply types, which don't carry it yet.
    #[serde(default, deserialize_with = "approval::notes")]
    pub notes: Vec<approval::Note>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct Layer {
    pub layer: String,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub document: Value,
}

impl Show {
    pub fn value_at(&self, pointer: &str) -> Option<&Value> {
        self.effective.pointer(pointer)
    }

    pub fn source_of(&self, pointer: &str) -> Option<&str> {
        self.sources.get(pointer).map(String::as_str)
    }

    pub fn default_of(&self, pointer: &str) -> Option<&Value> {
        self.layers
            .iter()
            .find(|layer| layer.layer == "default")?
            .document
            .pointer(pointer)
    }
}

pub fn decode_show(body: &[u8]) -> Result<Show, serde_json::Error> {
    serde_json::from_slice(body)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WatchEvent {
    Resync(Modules),
    Change {
        module_id: String,
        /// The project whose row changed; none for the module's own row.
        project_id: Option<String>,
        workspace_id: Option<String>,
        approved_generation: Option<u64>,
        active_generation: Option<u64>,
        status: Status,
        status_reason: Option<String>,
        schema_digest: Option<String>,
        pending_plan: Option<String>,
        // Boxed: with a file's path it is far larger than the other fields.
        file_error: Option<Box<FileError>>,
        view_problems: Option<Vec<ViewProblem>>,
    },
}

/// Unknown event names can be added by a newer daemon without ending the watch.
pub fn decode_watch(body: &[u8]) -> Result<Option<WatchEvent>, serde_json::Error> {
    let value: Value = serde_json::from_slice(body)?;
    let event: String = member(&value, "event")?;
    match event.as_str() {
        "resync" => modules_from_value(&value).map(|modules| Some(WatchEvent::Resync(modules))),
        "change" => Ok(Some(WatchEvent::Change {
            module_id: member(&value, "module_id")?,
            project_id: optional(&value, "project_id")?,
            workspace_id: optional(&value, "workspace_id")?,
            approved_generation: optional(&value, "approved_generation")?,
            active_generation: optional(&value, "active_generation")?,
            status: member(&value, "status")?,
            status_reason: optional(&value, "status_reason")?,
            schema_digest: optional(&value, "schema_digest")?,
            pending_plan: optional(&value, "pending_plan")?,
            file_error: optional(&value, "file_error")?,
            view_problems: optional(&value, "view_problems")?,
        })),
        _ => {
            crate::log_line!("config.watch: skipping unknown event {event}");
            Ok(None)
        }
    }
}

impl Modules {
    pub fn apply(&mut self, event: WatchEvent) -> bool {
        match event {
            WatchEvent::Resync(modules) => {
                if *self == modules {
                    return false;
                }
                *self = modules;
                true
            }
            WatchEvent::Change {
                module_id,
                project_id,
                workspace_id,
                approved_generation,
                active_generation,
                status,
                status_reason,
                schema_digest,
                pending_plan,
                file_error,
                view_problems,
            } => {
                // A project's change is for that project's row alone, never
                // the module's own.
                let rows = if project_id.is_some() {
                    &mut self.projects
                } else {
                    &mut self.modules
                };
                let Some(row) = rows
                    .iter_mut()
                    .find(|row| row.module_id == module_id && row.project_id == project_id)
                else {
                    crate::log_line!(
                        "config.watch: ignoring change for unheld row {module_id} {project_id:?}"
                    );
                    return false;
                };
                let next = ModuleRow {
                    workspace_id: workspace_id.or_else(|| row.workspace_id.clone()),
                    approved_generation,
                    active_generation,
                    status,
                    status_reason,
                    schema_digest,
                    pending_plan,
                    // A change without it says the file reads again.
                    file_error: file_error.map(|error| *error),
                    view_problems,
                    ..row.clone()
                };
                if *row == next {
                    return false;
                }
                *row = next;
                true
            }
        }
    }

    /// The projects whose settings file for `module_id` Subconscious refused,
    /// each with its reason, in the order Subconscious lists them.
    pub fn refused_projects<'a>(
        &'a self,
        module_id: &'a str,
    ) -> impl Iterator<Item = (&'a str, &'a FileError)> {
        self.projects
            .iter()
            .filter(move |row| row.module_id == module_id)
            .filter_map(|row| Some((row.project_id.as_deref()?, row.file_error.as_ref()?)))
    }

    /// Those projects by what Subconscious refused, in the order it first
    /// names each reason. One file in a workspace's folder is refused once
    /// per project of that workspace, so a page that listed every project's
    /// line would repeat one reason many times.
    pub fn refused_files(&self, module_id: &str) -> Vec<RefusedFiles> {
        let mut groups: Vec<RefusedFiles> = Vec::new();
        for (project, error) in self.refused_projects(module_id) {
            let reason = match error.setting_pointer(module_id, project) {
                Some(pointer) => RefusalReason::Setting(pointer.to_string()),
                None => RefusalReason::File(error.message.clone()),
            };
            // Where Subconscious names the file, each file is its own
            // group: two projects' files refused for the same thing are two
            // files to fix, and one workspace file is one.
            match groups.iter_mut().find(|group| {
                group.code == error.code && group.reason == reason && group.path == error.path
            }) {
                Some(group) => group.projects.push(project.to_string()),
                None => groups.push(RefusedFiles {
                    code: error.code.clone(),
                    reason,
                    layer: error.layer.clone(),
                    path: error.path.clone(),
                    projects: vec![project.to_string()],
                }),
            }
        }
        groups
    }
}

/// The projects whose settings for one module Subconscious refused for one
/// reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefusedFiles {
    pub code: String,
    pub reason: RefusalReason,
    /// Whose file it is, `project` or `workspace`, and the file's path,
    /// where Subconscious names them ([`FileError::layer`]).
    pub layer: Option<String>,
    pub path: Option<String>,
    pub projects: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RefusalReason {
    /// The JSON pointer of the refused setting.
    Setting(String),
    /// The daemon's display text for a refusal of the whole file.
    File(String),
}

/// A typed reply as the daemon sent it, for the decoders that read samples.
fn reencoded(reply: &impl Serialize) -> Vec<u8> {
    serde_json::to_vec(reply).expect("a reply subc-control decoded encodes again")
}

/// The modules and stamp from `config.modules` or a watch's resync.
pub fn modules_of(modules: Vec<ConfigModule>, stamped: bool) -> Result<Modules, serde_json::Error> {
    decode_modules(&reencoded(&ConfigControlResponse::Modules {
        modules,
        stamped,
    }))
}

/// A module's schema from `config.schema`.
pub fn schema_of(reply: ConfigSchemaResponse) -> Result<Schema, serde_json::Error> {
    decode_schema(&reencoded(&ConfigControlResponse::Schema {
        module_id: reply.module_id,
        schema_digest: reply.schema_digest,
        schema: reply.schema,
        dependencies: reply.dependencies,
    }))
}

/// A module's settings from `config.show`.
pub fn show_of(reply: ConfigShowResponse) -> Result<Show, serde_json::Error> {
    decode_show(&reencoded(&ConfigControlResponse::Show {
        module_id: reply.module_id,
        project_id: reply.project_id,
        through: reply.through,
        stamped: reply.stamped,
        base_generation: reply.base_generation,
        effective: reply.effective,
        sources: reply.sources,
        layers: reply.layers,
        file_error: reply.file_error,
        pending_plan: reply.pending_plan,
        // A stamped install's mark that the module's new build declares
        // settings nobody has approved yet. The app doesn't show it yet;
        // it is passed on so the reply reads as Subconscious sent it.
        declaration_pending: reply.declaration_pending,
        // As in `schema_of`, no module that would provide a need is named.
        dependencies: reply.dependencies,
    }))
}

/// The review of a plan from `config.plan` or `config.plan_get`.
///
/// A typed reply can lose optional fields before this conversion. Tests
/// decode the same saved service replies both ways and compare the authors.
pub fn plan_of(view: ConfigPlanView) -> Result<PlanView, serde_json::Error> {
    decode_plan(&reencoded(&ConfigControlResponse::Plan { view }))
}

/// One event of `config.watch`; None for an event this app doesn't read.
pub fn watch_of(event: ConfigWatchEvent) -> Result<Option<WatchEvent>, serde_json::Error> {
    decode_watch(&reencoded(&ConfigWatchResponse::new(event)))
}

/// A plan's digest as the typed calls take it.
pub fn digest(text: &str) -> Result<Digest, serde_json::Error> {
    serde_json::from_value(Value::String(text.to_string()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub module_id: String,
    pub layer: String,
    pub path: String,
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub action: EditAction,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EditAction {
    Set(Value),
    Remove,
}

impl Edit {
    /// The edit as the typed `config.plan` call takes it.
    pub fn config_edit(&self) -> ConfigEdit {
        ConfigEdit {
            module_id: self.module_id.clone(),
            layer: self.layer.clone(),
            workspace_id: self.workspace_id.clone(),
            project_id: self.project_id.clone(),
            path: self.path.clone(),
            action: match &self.action {
                EditAction::Set(value) => ConfigEditAction::Set { set: value.clone() },
                EditAction::Remove => ConfigEditAction::Remove { remove: true },
            },
        }
    }
}

/// The `config.plan` request the typed call sends for these edits, as bytes
/// the samples can be compared with.
pub fn plan_request(edits: &[Edit], base_generations: BTreeMap<String, u64>) -> Value {
    serde_json::to_value(ConfigControlRequest::Plan {
        base_generations: Some(base_generations),
        edits: Some(edits.iter().map(Edit::config_edit).collect()),
    })
    .expect("a plan request encodes")
}

/// A part (module) that doesn't run, whose changed settings files a plan
/// leaves out (`waiting_modules` in the plan's view). For display only: what
/// an approval covers is the plan its digest names.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct WaitingModule {
    /// The module's id. Never read for a decision, so a row that leaves it
    /// out still shows its sentence.
    #[serde(default)]
    pub module_id: String,
    /// Why it doesn't run: `off`, `stopped`, `failed`, `starting`,
    /// `not_running`, or a word a newer service adds. Kept as text and
    /// read leniently, so no state makes a row or the plan unreadable.
    #[serde(default, deserialize_with = "state_word")]
    pub state: String,
    /// The service's finished sentence for the person, shown as it is. No
    /// default: a row without it has nothing to show, and failing the plan
    /// beats dropping the row, which would leave `waiting_modules` empty
    /// for a settings writer checking that no part was left out.
    pub message: String,
}

fn state_word<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Ok(Value::deserialize(deserializer)?
        .as_str()
        .unwrap_or("")
        .to_owned())
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlanView {
    pub digest: String,
    pub short_digest: String,
    pub base_revision: u64,
    pub fields: Vec<ChangedField>,
    pub refusals: Vec<Refusal>,
    pub transitions: Vec<Transition>,
    /// Whether the install had no release stamp when the plan was made, from
    /// the view's own `unstamped` member. A view without the member reads as
    /// stamped, as Subconscious's typed view reads it. Only a daemon older
    /// than the pinned samples' tag v1.8 (`fixtures/config-settings-v1`)
    /// leaves it out.
    pub unstamped: bool,
    /// Whether every change only tightens a bound the module marks as one
    /// that may only get stricter (`tightening_only`), which the daemon
    /// can apply without a check unless every change needs confirmation.
    /// The view leaves it out
    /// otherwise, and older daemons never send it, so absent reads as a
    /// change that asks.
    pub tightening_only: bool,
    /// Parts that don't run whose changed settings files this plan leaves
    /// out, each in the service's words (`waiting_modules`). Absent reads as
    /// empty: an older service never sends it, a plan that leaves no part out
    /// doesn't either, and neither does `ConfigPlanView` before
    /// `subc-control` 0.52.23. Display only, outside the digest. A boxed
    /// slice keeps `PlanView` small enough for enums that hold it unboxed.
    pub waiting_modules: Box<[WaitingModule]>,
    /// Whether nothing outside `waiting_modules` changed, so the service
    /// keeps no plan to apply (`nothing_to_approve`). Absent reads as
    /// `false`: an older service never sends it, and neither does
    /// `ConfigPlanView` before `subc-control` 0.52.23.
    pub nothing_to_approve: bool,
    pub raw: Value,
}

impl PlanView {
    /// Whether applying this from the app may open "Verify it's you". It
    /// doesn't without Settings protection, nor for a change that only
    /// tightens protections or is ordinary, in the module's own word for a
    /// setting that can't let anything do more. The level Locked asks for those
    /// too, which the plan doesn't say; the service decides at the apply.
    pub fn asks(&self) -> bool {
        !self.unstamped && !self.tightening_only && !self.only_harmless()
    }

    /// Whether the service gave a direction for every change, and none of them
    /// loosens anything or can't be told.
    fn only_harmless(&self) -> bool {
        let rows = |value: Option<&Value>| value.and_then(Value::as_array).map(Vec::len);
        let fields = rows(self.raw.pointer("/plan/changeset/fields"));
        let directions = self.raw.get("field_directions").and_then(Value::as_array);
        directions.is_some_and(|directions| {
            !directions.is_empty()
                && Some(directions.len()) == fields
                && directions.iter().all(|row| {
                    let direction = row.get("direction").and_then(Value::as_str);
                    matches!(direction, Some("tightens" | "ordinary"))
                })
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ChangedField {
    pub module_id: String,
    pub project_id: Option<String>,
    pub path: String,
    pub old: Option<Value>,
    pub new: Option<Value>,
    pub old_source: Option<String>,
    pub new_source: Option<String>,
    pub apply: String,
    pub reasons: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Refusal {
    pub module_id: String,
    pub path: String,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transition {
    pub module_id: String,
    pub transition: String,
    pub explanation: String,
    pub waits_for_daemon_restart: bool,
    pub waits_for_next_start: bool,
}

impl PlanView {
    /// Whether the module refused nothing in this plan. A plan with
    /// `nothing_to_approve` can still have no refusals, so what offers an
    /// approval checks `nothing_to_approve` too, and a writer of its own
    /// edits treats such a plan as not making its change.
    pub fn can_apply(&self) -> bool {
        self.refusals.is_empty()
    }
}

/// Reads the daemon's canonical review, shared by plan and plan_get replies.
pub fn decode_plan(body: &[u8]) -> Result<PlanView, serde_json::Error> {
    let reply: Value = serde_json::from_slice(body)?;
    plan_view(member(&reply, "view")?)
}

fn plan_view(mut raw: serde_json::Map<String, Value>) -> Result<PlanView, serde_json::Error> {
    // Keep the retained view in the same form as the typed reply, which
    // serializes a missing unstamped flag as false.
    raw.entry("unstamped").or_insert(Value::Bool(false));
    let raw = Value::Object(raw);
    let digest: String = member(&raw, "digest")?;
    let short_digest = digest
        .strip_prefix("sha256:")
        .unwrap_or(&digest)
        .chars()
        .take(16)
        .collect();
    let plan: Value = member(&raw, "plan")?;
    let changeset: Value = member(&plan, "changeset")?;
    let apply_plan: serde_json::Map<String, Value> = member(&changeset, "apply_plan")?;
    let rows: Vec<Value> = member(&changeset, "fields")?;
    let fields = rows
        .iter()
        .map(|field| {
            Ok(ChangedField {
                module_id: member(field, "module_id")?,
                project_id: optional(field, "project_id")?,
                path: member(field, "path")?,
                old: changed_value(&member::<Value>(field, "old")?)?,
                new: changed_value(&member::<Value>(field, "new")?)?,
                old_source: optional(field, "old_source")?,
                new_source: optional(field, "new_source")?,
                apply: member(field, "apply")?,
                reasons: member(field, "reasons")?,
            })
        })
        .collect::<Result<_, serde_json::Error>>()?;
    // Plans refused before any transition is planned can omit this map.
    let by_module: serde_json::Map<String, Value> = match apply_plan.get("module_transitions") {
        Some(rows) => serde_json::from_value(rows.clone())?,
        None => serde_json::Map::new(),
    };
    let transitions = by_module
        .iter()
        .map(|(module_id, transition)| {
            Ok(Transition {
                module_id: module_id.clone(),
                transition: member(transition, "transition")?,
                explanation: member(transition, "explanation")?,
                waits_for_daemon_restart: member(transition, "waits_for_daemon_restart")?,
                waits_for_next_start: member(transition, "waits_for_next_start")?,
            })
        })
        .collect::<Result<_, serde_json::Error>>()?;
    // The view supplies every refusal we show. It may add reasons of its
    // own, but cannot be empty when project_refusals or edit_refusals
    // lists a reason to refuse the plan.
    let refusals: Vec<Refusal> = optional(&raw, "refusals")?.unwrap_or_default();
    if refusals.is_empty() {
        for field in ["project_refusals", "edit_refusals"] {
            if let Some(rows) = apply_plan.get(field)
                && !rows.as_array().is_some_and(Vec::is_empty)
            {
                return Err(invalid("settings plan has inconsistent refusals"));
            }
        }
    }
    // Absent from an older service, and from `ConfigPlanView` before
    // `subc-control` 0.52.23, so neither member is sent by every reply.
    let waiting_modules: Vec<WaitingModule> =
        optional(&raw, "waiting_modules")?.unwrap_or_default();
    let nothing_to_approve = optional(&raw, "nothing_to_approve")?.unwrap_or(false);
    Ok(PlanView {
        digest,
        short_digest,
        base_revision: member(&raw, "base_revision")?,
        fields,
        refusals,
        transitions,
        unstamped: member(&raw, "unstamped")?,
        tightening_only: optional(&raw, "tightening_only")?.unwrap_or(false),
        waiting_modules: waiting_modules.into_boxed_slice(),
        nothing_to_approve,
        raw,
    })
}

fn changed_value(value: &Value) -> Result<Option<Value>, serde_json::Error> {
    let kind: String = member(value, "kind")?;
    if kind == "value" {
        member(value, "value").map(Some)
    } else {
        // The complete view retains the discriminator for non-value and future kinds.
        Ok(None)
    }
}

fn member<T: DeserializeOwned>(value: &Value, key: &str) -> Result<T, serde_json::Error> {
    let value = value.get(key).ok_or_else(|| {
        <serde_json::Error as serde::de::Error>::custom(format!("missing field {key}"))
    })?;
    serde_json::from_value(value.clone())
}

fn optional<T: DeserializeOwned>(value: &Value, key: &str) -> Result<Option<T>, serde_json::Error> {
    match value.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone()).map(Some),
    }
}

fn invalid(message: &str) -> serde_json::Error {
    serde::de::Error::custom(message)
}

/// Known operation errors have wording independent of a daemon version's message.
pub fn refusal_sentence(code: &str) -> Option<&'static str> {
    Some(match code {
        "config_changed_since_review" => {
            "These settings changed since you opened them. Review the change again."
        }
        // `config.plan_get` and `config.plan_discard` name a missing plan
        // one way and `config.apply` the other.
        "unknown_plan" | "plan_unknown" => {
            "This change is no longer waiting: it was applied, discarded or replaced."
        }
        "plan_refused" => "The module refused part of this change, so none of it applied.",
        "approval_surface_unavailable" => {
            "There is no way to approve this change right now: neither this computer's prompt \
             nor your phone can take it."
        }
        "owner_required" => "Only the user that CortexKit runs as can change its settings.",
        "config_gate_inactive" => "CortexKit keeps no settings on this computer.",
        "plan_in_review" => "This change is being approved right now, so it can't be discarded.",
        "unknown_module" => "CortexKit doesn't know this module.",
        "module_ungated" => "This module isn't managed here yet.",
        "layer_not_served" => "Workspace and project settings can't be changed here yet.",
        _ => return None,
    })
}

/// The code of a change that only a person may make: turning settings
/// protection on or off, or going back to earlier settings.
const PERSON_ONLY: &str = "person_only";

/// Why a settings plan or apply got no answer, in words for the person: a known
/// refusal in this app's words, another refusal in Subconscious's own, and a
/// call that never reached it as any unanswered call reads.
pub fn said(error: &subc_client_rs::CallError) -> String {
    match error {
        // The service's sentence names who may do it and where, in full.
        subc_client_rs::CallError::Module(refusal)
            if refusal.code == PERSON_ONLY && !refusal.message.trim().is_empty() =>
        {
            refusal.message.clone()
        }
        subc_client_rs::CallError::Module(refusal) => refusal_sentence(&refusal.code).map_or_else(
            || format!("CortexKit refused: {}", refusal.message),
            str::to_string,
        ),
        other => super::out_of_reach("Subconscious", other),
    }
}

fn read_failure(error: &subc_client_rs::CallError, what: &str, retries: bool) -> String {
    match error {
        subc_client_rs::CallError::Module(refusal) => refusal_sentence(&refusal.code).map_or_else(
            || {
                super::read_refusal(
                    "Subconscious",
                    what,
                    &refusal.code,
                    &refusal.message,
                    retries,
                    None,
                )
            },
            str::to_owned,
        ),
        other => super::out_of_reach("Subconscious", other),
    }
}

/// What [`schema_failure`] says where CortexKit's service has no description
/// of a module's settings. Without settings protection the service knows it
/// only while the module is connected, so this stands for a module that isn't
/// running as well as for one that has no settings at all.
pub const NO_DESCRIPTION: &str = "This module has no settings.";

/// Why the description of `module`'s settings (`config.schema`) couldn't be
/// read, in words for the person that name the module where the refusal is
/// about it.
pub fn schema_failure(module: &str, error: &subc_client_rs::CallError) -> String {
    let subc_client_rs::CallError::Module(refusal) = error else {
        return super::out_of_reach(module, error);
    };
    match refusal.code.as_str() {
        "module_ungated" => NO_DESCRIPTION.into(),
        "unknown_module" => {
            let who = crate::module_names::label(module);
            format!("{who} isn\u{2019}t set up on this computer.")
        }
        code => refusal_sentence(code).map_or_else(
            || super::read_refusal(module, "its settings", code, &refusal.message, false, None),
            str::to_owned,
        ),
    }
}

/// What `config.apply` did with a change.
pub mod apply;
/// Whether settings and program files need approval before they are used,
/// and what an update brought meanwhile.
pub mod approval;
pub mod authors;
/// A change made in a module's settings file outside this app, which waits
/// for approval.
pub mod file_change;
/// What a setting has to do with models.
pub mod models;
pub use models::Models;
/// When Settings follows the daemon and reads the page on screen.
pub mod lifecycle;
/// The safety levels and the settings each one sets.
pub mod safety;

/// Where a draft writes. A workspace's show may travel through any project in
/// it, but that project's id is never part of the draft or its edits.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    #[default]
    User,
    Workspace(String),
    Project(String),
}

impl Level {
    pub fn layer(&self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Workspace(_) => "workspace",
            Self::Project(_) => "project",
        }
    }

    /// The document this level can change, not the combined effective value.
    pub fn document<'a>(&self, show: &'a Show) -> Option<&'a Value> {
        show.layers.iter().find_map(|layer| {
            let matches_id = match self {
                Self::User => true,
                Self::Workspace(id) => layer.workspace_id.as_ref() == Some(id),
                Self::Project(id) => layer.project_id.as_ref() == Some(id),
            };
            (layer.layer == self.layer() && matches_id).then_some(&layer.document)
        })
    }
}

/// Which edits are held, reviewed, saved and discarded together. Only the app
/// knows the partition: the daemon sees the module and the edit's layer.
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum DraftPart {
    /// The module's own page, and Settings search.
    #[default]
    Module,
    /// Settings' Spending page.
    SpendLimits,
    /// Settings for one project in the user's own file, not the project's file.
    PersonalProject(String),
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DraftKey {
    pub module_id: String,
    pub level: Level,
    pub part: DraftPart,
}

impl DraftKey {
    pub fn new(module_id: impl Into<String>, level: Level) -> Self {
        Self {
            module_id: module_id.into(),
            level,
            part: DraftPart::Module,
        }
    }

    /// The project ID selects the entry in the user document; it does not route the edit.
    pub fn personal_project(module_id: impl Into<String>, project_id: impl Into<String>) -> Self {
        Self::new(module_id, Level::User).with_part(DraftPart::PersonalProject(project_id.into()))
    }

    /// The same module and level, for the edits another page holds.
    pub fn with_part(mut self, part: DraftPart) -> Self {
        self.part = part;
        self
    }

    pub fn edit(&self, path: String, action: EditAction) -> Edit {
        let (workspace_id, project_id) = match &self.level {
            Level::User => (None, None),
            Level::Workspace(id) => (Some(id.clone()), None),
            Level::Project(id) => (None, Some(id.clone())),
        };
        Edit {
            module_id: self.module_id.clone(),
            layer: self.level.layer().into(),
            path,
            workspace_id,
            project_id,
            action,
        }
    }
}

/// The two accepted effective values used to preview a level's draft.
#[derive(Clone, Debug, PartialEq)]
pub struct ShowPair {
    pub shown: Show,
    pub above: Show,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    /// A page whose settings couldn't be read says why by the module's name.
    #[test]
    fn a_failed_description_says_why_for_the_module_it_is_about() {
        use subc_client_rs::CallError;
        let refused = |code: &str| {
            let body = subc_protocol::ErrorBody::new(code, "a technical cause");
            schema_failure("magic-context", &CallError::Module(body))
        };
        let who = crate::module_names::label("magic-context");
        assert_eq!(
            refused("busy"),
            format!("{who} couldn\u{2019}t give its settings.")
        );
        assert_eq!(refused("module_ungated"), NO_DESCRIPTION);
        assert_eq!(
            refused("unknown_module"),
            format!("{who} isn\u{2019}t set up on this computer.")
        );
        let late = CallError::OutcomeUnknown("read timed out after 20 s".into());
        assert_eq!(
            schema_failure("magic-context", &late),
            format!("{who} didn\u{2019}t answer in time.")
        );
    }

    /// A watch that asks for projects lists a module once, with its projects'
    /// rows apart. A project's refused file is said on that project alone,
    /// and a later full list replaces the projects too.
    #[test]
    fn a_projects_refused_file_is_kept_on_that_project_alone() {
        let event = |name: &str| decode_watch(&bytes(&sample(name))).unwrap().unwrap();
        let WatchEvent::Resync(mut held) = event("project-watch.resync.json") else {
            panic!("the first event is the full list")
        };
        let [module, daemon] = held.modules.as_slice() else {
            panic!("the module is listed once, beside the daemon");
        };
        assert_eq!(module.module_id, "a");
        assert_eq!(module.project_id, None);
        assert_eq!(daemon.module_id, "daemon");
        assert_eq!(daemon.project_id, None);
        let projects: Vec<_> = held
            .projects
            .iter()
            .map(|row| (row.project_id.as_deref(), row.workspace_id.as_deref()))
            .collect();
        assert_eq!(projects, [(Some("A"), Some("W")), (Some("B"), Some("W"))]);
        assert_eq!(held.refused_projects("a").count(), 0);

        held.apply(event("project-watch.change.json"));
        let refused: Vec<_> = held
            .refused_projects("a")
            .map(|(project, error)| (project, error.code.as_str()))
            .collect();
        assert_eq!(refused, [("B", "bound_violated")]);
        assert_eq!(
            held.modules[0].file_error, None,
            "the person's own file is still read"
        );
        assert_eq!(held.refused_projects("another-module").count(), 0);

        // Project B left the registry, and A's file broke meanwhile.
        held.apply(event("project-watch.drop.resync.json"));
        let refused: Vec<_> = held
            .refused_projects("a")
            .map(|(project, error)| (project, error.code.as_str()))
            .collect();
        assert_eq!(refused, [("A", "value_invalid")]);
        assert_eq!(held.projects.len(), 1);
    }

    /// One workspace file refused for every project of the workspace reads
    /// as one file with its projects. Two projects' own files refused for
    /// the same thing stay two files. A Subconscious that doesn't name the
    /// file yet still brings the same reason together. The rows are shaped
    /// as a live Subconscious sends them.
    #[test]
    fn projects_refused_for_one_file_come_together() {
        let row =
            |module: &str, project: &str, code: &str, at: &str, file: Option<(&str, &str)>| {
                let mut error =
                    json!({"code": code, "message": format!("{module}/{project}: {at}")});
                if let Some((layer, path)) = file {
                    error["layer"] = json!(layer);
                    error["path"] = json!(path);
                }
                json!({
                    "module_id": module, "gated": true, "status": "adopted",
                    "project_id": project, "workspace_id": "w", "file_error": error
                })
            };
        let shared = Some(("workspace", "/w/.cortexkit/router.jsonc"));
        let held = modules_from_value(&json!({
            "stamped": false,
            "modules": [
                {"module_id": "router", "gated": true, "status": "adopted"},
                row("router", "pj-1", "layer_forbidden", "/consumers", shared),
                row("router", "pj-2", "value_invalid", "/mode",
                    Some(("project", "/w/two/.cortexkit/router.jsonc"))),
                row("router", "pj-3", "layer_forbidden", "/consumers", shared),
                {"module_id": "router", "gated": true, "status": "adopted",
                 "project_id": "pj-4", "workspace_id": "w"},
                row("router", "pj-5", "value_invalid", "/mode",
                    Some(("project", "/w/five/.cortexkit/router.jsonc"))),
                row("older", "pj-1", "layer_forbidden", "/consumers", None),
                row("older", "pj-3", "layer_forbidden", "/consumers", None),
            ]
        }))
        .unwrap();
        let files: Vec<_> = held
            .refused_files("router")
            .into_iter()
            .map(|group| (group.layer, group.path, group.reason, group.projects))
            .collect();
        let text = |s: &str| Some(s.to_string());
        assert_eq!(
            files,
            [
                (
                    text("workspace"),
                    text("/w/.cortexkit/router.jsonc"),
                    RefusalReason::Setting("/consumers".into()),
                    vec!["pj-1".to_string(), "pj-3".to_string()],
                ),
                (
                    text("project"),
                    text("/w/two/.cortexkit/router.jsonc"),
                    RefusalReason::Setting("/mode".into()),
                    vec!["pj-2".to_string()],
                ),
                (
                    text("project"),
                    text("/w/five/.cortexkit/router.jsonc"),
                    RefusalReason::Setting("/mode".into()),
                    vec!["pj-5".to_string()],
                ),
            ]
        );
        assert_eq!(
            held.refused_files("older"),
            [RefusedFiles {
                code: "layer_forbidden".into(),
                reason: RefusalReason::Setting("/consumers".into()),
                layer: None,
                path: None,
                projects: vec!["pj-1".into(), "pj-3".into()],
            }]
        );
    }

    /// Subconscious's samples name the refused file: the project's own for a
    /// value out of bounds, the workspace's for one that doesn't read.
    #[test]
    fn a_refused_project_file_is_named_where_subconscious_names_it() {
        let event = |name: &str| decode_watch(&bytes(&sample(name))).unwrap().unwrap();
        let WatchEvent::Resync(mut held) = event("project-watch.resync.json") else {
            panic!("the first event is the full list")
        };
        held.apply(event("project-watch.change.json"));
        let files = held.refused_files("a");
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].layer.as_deref(), Some("project"));
        assert_eq!(
            files[0].path.as_deref(),
            Some("/home/example/repos/private/.cortexkit/a.jsonc")
        );
        held.apply(event("project-watch.drop.resync.json"));
        let files = held.refused_files("a");
        assert_eq!(files[0].layer.as_deref(), Some("workspace"));
        assert_eq!(
            files[0].path.as_deref(),
            Some("/home/example/repos/workspace/.cortexkit/a.jsonc")
        );
        assert_eq!(held.refused_projects("a").next().unwrap().1.pointer, None);
        assert_eq!(
            files[0].reason,
            RefusalReason::File(
                "configuration must be JSON with unique keys and lossless finite numbers".into()
            )
        );
    }

    #[test]
    fn settings_only_name_an_unknown_setting_for_the_same_file_pointer_and_rule() {
        let ConfigControlResponse::Modules { modules, stamped } =
            serde_json::from_value(sample("modules.view-problems.reply.json")).unwrap()
        else {
            panic!("expected a list")
        };
        let listed = modules_of(modules, stamped).unwrap();
        let reply: ConfigWatchResponse =
            serde_json::from_value(sample("watch.view-problems.resync.json")).unwrap();
        let WatchEvent::Resync(mut held) = watch_of(reply.event).unwrap().unwrap() else {
            panic!("expected the current list")
        };
        for list in [&listed, &held] {
            let row = list
                .modules
                .iter()
                .find(|r| r.module_id == "sample-rename")
                .unwrap();
            assert_eq!(
                row.unknown_user_setting(),
                Some(("/config/cortexkit/sample-rename.jsonc", "/old_key"))
            );
        }
        let mut change = sample("watch.view-problems.resync.json")["modules"][0].clone();
        change["event"] = json!("change");
        let event = |value: &Value| decode_watch(&bytes(value)).unwrap().unwrap();
        for (field, other) in [
            ("scope", "workspace"),
            ("file", "/other"),
            ("pointer", "/other"),
            ("rule", "type"),
            ("code", "other"),
        ] {
            let mut unrelated = change.clone();
            unrelated["view_problems"][0][field] = json!(other);
            assert!(held.apply(event(&unrelated)));
            assert_eq!(held.modules[0].unknown_user_setting(), None, "{field}");
        }
        assert!(held.apply(event(&change)));
        assert!(held.modules[0].unknown_user_setting().is_some());
        change.as_object_mut().unwrap().remove("view_problems");
        assert!(held.apply(event(&change)));
        assert_eq!(held.modules[0].unknown_user_setting(), None);
    }

    #[test]
    fn settings_watch_places_the_refusal_by_pointer_not_message() {
        let watch = |body| {
            let reply: ConfigWatchResponse = serde_json::from_value(body).unwrap();
            watch_of(reply.event).unwrap().unwrap()
        };
        let WatchEvent::Resync(mut held) = watch(sample("project-watch.resync.json")) else {
            panic!("the first event is the full list")
        };
        let mut change = sample("project-watch.change.json");
        change["file_error"]["message"] = json!("/other is not valid here (bound_violated)");
        held.apply(watch(change));
        let files = held.refused_files("a");
        assert_eq!(files.len(), 1);
        assert_eq!(
            files[0].reason,
            RefusalReason::Setting("/limit".into()),
            "the structured pointer names the setting even when the message starts with another path"
        );
    }

    #[test]
    fn settings_status_file_errors_carry_the_refused_setting() {
        for (name, projects, pointer) in [
            ("project-status-file-errors.json", &["A"][..], "/limit"),
            (
                "project-status-workspace-file-error.json",
                &["A", "B"][..],
                "/consumers",
            ),
        ] {
            let mut reply = sample(name)["reply"].take();
            for error in reply["status"]["file_errors"].as_array_mut().unwrap() {
                error["message"] = json!("This setting was refused.");
            }
            let ConfigControlResponse::Status { status } = serde_json::from_value(reply).unwrap()
            else {
                panic!("not a status reply: {name}")
            };
            assert_eq!(status.file_errors.len(), projects.len(), "{name}");
            for (row, project) in status.file_errors.iter().zip(projects) {
                assert_eq!(row.project_id.as_deref(), Some(*project), "{name}");
                let error: FileError = serde_json::from_slice(&reencoded(&row.error)).unwrap();
                assert_eq!(
                    error.setting_pointer(&row.module_id, project),
                    Some(pointer),
                    "{name}"
                );
            }
        }
    }

    /// AFT declares `$schema` so editors can check its settings file. It is
    /// no setting, so the page leaves it out; a nested `$schema` stays.
    #[test]
    fn a_settings_files_schema_address_is_not_a_setting() {
        let body = fs::read(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../fixtures/aft-config-schema/config.schema.aft.json"),
        )
        .unwrap();
        let raw: Value = serde_json::from_slice(&body).unwrap();
        assert!(
            raw["schema"]["properties"].get("$schema").is_some(),
            "AFT's declaration still names $schema"
        );
        let schema = decode_schema(&body).unwrap();
        assert!(
            schema
                .fields
                .iter()
                .all(|field| field.pointer != "/$schema")
        );
        assert!(
            schema
                .fields
                .iter()
                .any(|field| field.pointer == "/auto_update")
        );
        let nested = br#"{"module_id":"demo","schema_digest":"sha256:test","schema":{
            "properties": {"$schema": {"type":"string"},
                "group": {"type":"object","properties":{"$schema":{"type":"string"}}}}
        }}"#;
        let schema = decode_schema(nested).unwrap();
        assert_eq!(
            schema
                .fields
                .iter()
                .map(|f| f.pointer.as_str())
                .collect::<Vec<_>>(),
            ["/group"]
        );
        assert_eq!(schema.fields[0].children[0].pointer, "/group/$schema");
    }

    #[test]
    fn afts_pinned_schema_preserves_titles_and_field_kinds() {
        let folder =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/aft-config-schema");
        let manifest = fs::read(folder.join("SHA256SUMS")).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&manifest)),
            "c20a2635b69ae359701b8f39548244b22d9a736b56bf0b2350acf321503d0bc8"
        );
        let body = fs::read(folder.join("config.schema.aft.json")).unwrap();
        let listed = String::from_utf8(manifest).unwrap();
        assert_eq!(
            listed.split_whitespace().next(),
            Some(format!("{:x}", Sha256::digest(&body)).as_str()),
            "the sample is the bytes AFT listed"
        );

        let schema = decode_schema(&body).unwrap();
        // Every setting AFT declares is of a kind the settings page edits.
        // The cache folder takes one of three object shapes, which no single
        // control fits, so its schema carries `"x-ck-kind": "json"`: the
        // mark that lets the page edit a many-shaped value whole, as JSON
        // text. It is the only setting AFT marks so.
        fn kinds(fields: &[Field], unknown: &mut Vec<String>, json: &mut Vec<String>) {
            for field in fields {
                match &field.kind {
                    FieldKind::Unknown(_) => unknown.push(field.pointer.clone()),
                    FieldKind::Json => json.push(field.pointer.clone()),
                    _ => {}
                }
                kinds(&field.children, unknown, json);
            }
        }
        let (mut undrawn, mut as_json) = (Vec::new(), Vec::new());
        kinds(&schema.fields, &mut undrawn, &mut as_json);
        assert_eq!(undrawn, Vec::<String>::new());
        assert_eq!(as_json, ["/storage/cache_dir"]);

        // Every setting the page lists has a title of AFT's own, so none
        // shows under its raw name. (A list's items have no title in the
        // declaration; the page draws the list, not its items, as fields.)
        fn titles(fields: &[Field], all: &mut usize, untitled: &mut Vec<String>) {
            for field in fields {
                *all += 1;
                if field.title.is_none() {
                    untitled.push(field.pointer.clone());
                }
                titles(&field.children, all, untitled);
            }
        }
        let (mut all, mut untitled) = (0, Vec::new());
        titles(&schema.fields, &mut all, &mut untitled);
        assert_eq!(untitled, Vec::<String>::new());
        // AFT declares 133 properties; `$schema` is not a setting.
        assert_eq!(all, 132, "the settings the page lists for AFT");
    }

    use std::{collections::BTreeSet, fs, path::PathBuf};

    use sha2::{Digest as _, Sha256};

    use super::*;

    fn root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/config-settings-v1")
    }

    fn sample(name: &str) -> Value {
        serde_json::from_slice(&fs::read(root().join(name)).unwrap()).unwrap()
    }

    fn bytes(value: &Value) -> Vec<u8> {
        serde_json::to_vec(value).unwrap()
    }

    fn sample_reader(modules: &Modules) -> &ModuleRow {
        modules
            .modules
            .iter()
            .find(|row| row.module_id == "sample-reader")
            .unwrap()
    }

    fn edit(action: EditAction) -> Edit {
        Edit {
            module_id: "demo".into(),
            layer: "user".into(),
            path: "/limit".into(),
            workspace_id: None,
            project_id: None,
            action,
        }
    }

    #[test]
    fn settings_update_status_reads_with_setting_notes() {
        let ConfigControlResponse::Status { status } =
            serde_json::from_value(sample("status-update.reply.json")).unwrap()
        else {
            panic!("expected a settings status reply");
        };
        file_change::status_of(status).unwrap();
        // The sample records part of a history generation, not an entire reply.
        let history = sample("history-update.generation.json");
        assert!(history["changeset"]["apply_plan"]["setting_notes"].is_array());
    }

    #[test]
    fn pinned_bytes_match_producer_manifest() {
        let manifest = fs::read(root().join("SHA256SUMS")).unwrap();
        assert_eq!(
            format!("{:x}", Sha256::digest(&manifest)),
            "42caf86cb717b53452633f8609af7ba2f3bc5ffc8cdc4290e1f77dee36fa3776"
        );
        let mut names = BTreeSet::new();
        for line in std::str::from_utf8(&manifest).unwrap().lines() {
            let (hash, name) = line.split_once("  ").unwrap();
            assert!(names.insert(name.to_owned()));
            assert_eq!(
                format!("{:x}", Sha256::digest(fs::read(root().join(name)).unwrap())),
                hash,
                "{name}"
            );
        }
        let actual: BTreeSet<_> = fs::read_dir(root())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".json") || name.ends_with(".jsonl"))
            .collect();
        assert_eq!(names, actual);
        assert_eq!(names.len(), 250);
        assert_eq!(
            format!(
                "{:x}",
                Sha256::digest(fs::read(root().join("README.md")).unwrap())
            ),
            "4de89585555838788e2c4b06c57906431814385dbd8216ce952c3d3253efc5b2"
        );
    }

    fn stamp_root() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/config-stamp-v1")
    }

    fn stamp_sample(name: &str) -> Value {
        serde_json::from_slice(&fs::read(stamp_root().join(format!("{name}.json"))).unwrap())
            .unwrap()
    }

    /// An installed service can have one proposal but no device to send its
    /// card to. Exercise the client type as well as the raw JSON reader: the
    /// window only receives fields the client kept.
    #[test]
    fn typed_status_preserves_a_wait_without_an_approving_device() {
        let mut status = stamp_sample("status-stamped")["reply"]["status"].clone();
        status
            .as_object_mut()
            .unwrap()
            .remove("pending_settings_card");
        status["pending_settings_card_reason"] = "no approving device to send the card to".into();
        status["pending_proposals"] = 1.into();
        status["missing_approval_surfaces"] =
            serde_json::json!(["desktop (required for stamp)", "phone"]);
        let seen = |status: Value| {
            let typed: subc_control::config::ConfigStatus = serde_json::from_value(status).unwrap();
            approval::approval_of(typed).unwrap().waiting_without_card
        };
        assert_eq!(seen(status.clone()), Some(1));
        status["pending_proposals"] = 0.into();
        assert_eq!(seen(status), None);
    }

    /// The stamp and unstamp set records `config.status`, `config.stamp`,
    /// `config.unstamp`, `config.plan_get` and `config.apply` replies from the
    /// real handlers. The app reads those operations' replies on its settings
    /// pages, so each shape must pass the app's readers.
    #[test]
    fn config_stamp_status_and_plan_replies_decode_with_app_readers() {
        let statuses = [
            ("status-unstamped", "unstamped", 0),
            ("status-stamped", "stamped", 1),
            ("status-hand-edited", "stamped", 2),
            ("status-after-unstamp", "unstamped", 0),
        ];
        for (name, state, pending) in statuses {
            let reply = stamp_sample(name)["reply"].clone();
            let raw = file_change::decode_status(&serde_json::to_vec(&reply).unwrap()).unwrap();
            let typed: subc_control::config::ConfigStatus =
                serde_json::from_value(reply["status"].clone()).unwrap();
            assert_eq!(typed.state, state, "{name}");
            assert_eq!(typed.pending_proposals, pending, "{name}");
            // Both stamped samples capture the project's file while it still waits.
            let waiting = if state == "stamped" {
                vec![file_change::WaitingProjectFile {
                    project_id: "project-one".into(),
                    module_id: "a".into(),
                    path: "/home/example/repos/project/.cortexkit/a.jsonc".into(),
                }]
            } else {
                Vec::new()
            };
            assert_eq!(raw.waiting_project_files, waiting, "{name}");
            assert_eq!(file_change::status_of(typed).unwrap(), raw, "{name}");
            assert_eq!(raw.card, None, "{name}");
        }

        let views = [
            ("stamp", 5),
            ("plan-get-stamp", 5),
            ("unstamp", 1),
            ("plan-get-unstamp", 1),
            ("pending-proposal", 2),
        ];
        for (name, fields) in views {
            let reply = stamp_sample(name)["reply"].clone();
            let raw = decode_plan(&serde_json::to_vec(&reply).unwrap()).unwrap();
            let typed: ConfigPlanView = serde_json::from_value(reply["view"].clone()).unwrap();
            let from_typed = plan_of(typed).unwrap();
            assert_eq!(
                raw.digest,
                reply["view"]["digest"].as_str().unwrap(),
                "{name}"
            );
            assert_eq!(from_typed.digest, raw.digest, "{name}");
            assert_eq!(from_typed.fields, raw.fields, "{name}");
            assert_eq!(from_typed.refusals, raw.refusals, "{name}");
            assert_eq!(from_typed.transitions, raw.transitions, "{name}");
            assert_eq!(raw.fields.len(), fields, "{name}");
            assert!(raw.can_apply(), "{name}");
        }
    }

    #[test]
    fn a_fleet_value_keeps_its_source_distinct_from_the_default_and_the_local_file() {
        let schema = decode_schema(&bytes(&sample("schema-fleet.reply.json"))).unwrap();
        let group = &schema.fields[0];
        assert_eq!(group.pointer, "/limits");
        assert_eq!(group.annotations["x-ck-fleet"], true);
        assert_eq!(group.children[0].pointer, "/limits/daily");
        assert!(!group.children[0].annotations.contains_key("x-ck-fleet"));

        let reply = sample("fleet-show.json")["reply"].clone();
        let typed: ConfigControlResponse = serde_json::from_value(reply.clone()).unwrap();
        let shown = decode_show(&bytes(&reply)).unwrap();
        assert_eq!(decode_show(&reencoded(&typed)).unwrap(), shown);
        assert_eq!(shown.layers.len(), 3);
        assert_eq!(shown.layers[1].layer, "fleet");
        assert_eq!(shown.layers[1].document, json!({"limit":9}));
        assert_eq!(shown.default_of("/limit"), Some(&json!(1)));
        assert_eq!(shown.value_at("/limit"), Some(&json!(9)));
        assert_eq!(shown.source_of("/limit"), Some("fleet"));
        assert_eq!(shown.value_at("/local"), Some(&json!(2)));
        assert_eq!(shown.source_of("/local"), Some("user"));
    }

    fn recorded_show(name: &str) -> Show {
        let record = sample(name);
        let reply = &record["reply"];
        let typed: ConfigControlResponse = serde_json::from_value(reply.clone()).unwrap();
        let shown = decode_show(&reencoded(&typed)).unwrap();
        assert_eq!(shown, decode_show(&bytes(reply)).unwrap(), "{name}");
        assert_eq!(shown.module_id, record["request"]["module_id"], "{name}");
        assert_eq!(
            shown.through.as_deref(),
            record["request"]["through"].as_str(),
            "{name}"
        );
        shown
    }

    #[test]
    fn a_reset_can_inherit_either_the_shared_value_or_the_default() {
        let shared = recorded_show("fleet-show-through-fleet.json");
        assert_eq!(shared.value_at("/limits/soft"), Some(&json!(7)));
        assert_eq!(shared.source_of("/limits/soft"), Some("fleet"));
        assert_eq!(shared.default_of("/limits/soft"), Some(&json!(1)));
        let absent = recorded_show("fleet-show-through-fleet-default.json");
        assert_eq!(absent.value_at("/limit"), Some(&json!(1)));
        assert_eq!(absent.source_of("/limit"), Some("default"));
        for show in [shared, absent] {
            assert_eq!(show.through.as_deref(), Some("fleet"));
            assert!(Level::User.document(&show).is_none());
        }
    }

    #[test]
    fn an_empty_local_map_and_removing_the_local_map_have_different_results() {
        const PROJECT: &str = "/spend_limits/project";
        const AMOUNT: &str = "/spend_limits/project/team/amount";
        for case in [
            "a-absent",
            "b-populated",
            "c-clear-project",
            "d-clear-with-sibling",
            "e-use-shared",
            "f-empty-parent",
            "g-empty-media",
            "j-shared-to-empty",
            "k-first-copy-same-values",
        ] {
            let file = |suffix: &str| format!("fleet-map-{case}-{suffix}.json");
            let shown = recorded_show(&file("show"));
            let inherited = recorded_show(&file("show-through-fleet"));
            assert_eq!(shown.base_generation, inherited.base_generation, "{case}");
            assert_eq!(inherited.through.as_deref(), Some("fleet"));
            assert_eq!(inherited.value_at(AMOUNT), Some(&json!(10)));
            assert_eq!(inherited.source_of(AMOUNT), Some("fleet"));
            let local = Level::User.document(&shown).unwrap();
            let plan = sample(&file("plan"));
            let saved: Value =
                serde_json::from_str(plan["user_file_after_apply"].as_str().unwrap()).unwrap();
            assert_eq!(local, &saved, "{case}");
            let reply: ConfigControlResponse =
                serde_json::from_value(plan["reply"].clone()).unwrap();
            let ConfigControlResponse::Plan { view } = reply else {
                panic!("{case}: not a plan")
            };
            let plan = decode_plan(&bytes(&plan["reply"])).unwrap();
            assert_eq!(plan_of(view).unwrap(), plan, "{case}");
            if matches!(case, "j-shared-to-empty" | "k-first-copy-same-values") {
                let clearing = case == "j-shared-to-empty";
                let paths: Vec<_> = plan
                    .fields
                    .iter()
                    .map(|field| field.path.as_str())
                    .collect();
                let period = "/spend_limits/project/team/period";
                if clearing {
                    assert_eq!(paths, [PROJECT, AMOUNT, period]);
                } else {
                    assert_eq!(paths, [AMOUNT, period]);
                }
                for field in &plan.fields {
                    assert_eq!(field.old_source.as_deref(), Some("fleet"));
                    assert_eq!(
                        field.new_source.as_deref(),
                        Some(if clearing { "default" } else { "user" })
                    );
                    assert_eq!(field.old == field.new, !clearing);
                }
                check_setting_status(&file("status"), PROJECT, 8, "applied_overridden");
            }
            match case {
                "c-clear-project" | "d-clear-with-sibling" | "j-shared-to-empty" => {
                    assert_eq!(local.pointer(PROJECT), Some(&json!({})));
                    assert_eq!(shown.value_at(PROJECT), Some(&json!({})));
                    assert_eq!(shown.source_of(PROJECT), Some("user"));
                    assert_eq!(shown.value_at(AMOUNT), None);
                }
                "b-populated" => {
                    assert_eq!(shown.value_at(AMOUNT), Some(&json!(4)));
                    assert_eq!(shown.source_of(AMOUNT), Some("user"));
                }
                "k-first-copy-same-values" => {
                    assert_eq!(shown.value_at(PROJECT), inherited.value_at(PROJECT));
                    assert_eq!(shown.source_of(AMOUNT), Some("user"));
                }
                _ => {
                    assert_eq!(local.pointer(PROJECT), None);
                    assert_eq!(shown.value_at(PROJECT), inherited.value_at(PROJECT));
                    assert_eq!(shown.source_of(AMOUNT), Some("fleet"));
                }
            }
            if case == "g-empty-media" {
                assert_eq!(shown.value_at("/spend_limits/media"), Some(&json!([])));
                assert_eq!(shown.source_of("/spend_limits/media"), Some("user"));
            }
        }
    }

    fn check_setting_status(name: &str, path: &str, count: usize, state: &str) {
        let record = sample(name);
        let typed: ConfigControlResponse = serde_json::from_value(record["reply"].clone()).unwrap();
        let ConfigControlResponse::FleetStatus { subjects } = typed else {
            panic!("{name}: expected shared settings status")
        };
        assert_eq!(subjects.len(), count);
        let rows: Vec<_> = subjects.iter().filter(|row| row.pointer == path).collect();
        assert_eq!(rows.len(), 1, "{name}: {path}");
        assert_eq!(serde_json::to_value(rows[0].state).unwrap(), state);
        // After reopening Settings, match each delivery by the record the
        // daemon returned for that setting, never its position in the list.
        for row in &subjects {
            let records = super::super::setting_status::SettingRecords::from_status(
                &subjects,
                &row.module_id,
                &row.pointer,
            )
            .unwrap()
            .expect("a recorded setting");
            assert!(records.pending.is_none());
            let accepted = records.accepted.unwrap();
            assert_eq!(accepted.id(), row.record_id);
            assert_eq!(Some(accepted.digest()), row.record_digest.as_deref());
        }
    }

    #[test]
    fn changing_the_daily_limit_locally_leaves_the_monthly_limit_shared() {
        let day = "/spend_limits/overall/day_usd";
        let month = "/spend_limits/overall/month_usd";
        for (case, before, after, source, status) in [
            ("h-day-here", 100, 75, "user", "applied_overridden"),
            ("i-day-back-to-shared", 75, 100, "fleet", "applied"),
        ] {
            let file = |suffix: &str| format!("fleet-split-{case}-{suffix}.json");
            let effective = recorded_show(&file("show"));
            let shared = recorded_show(&file("show-through-fleet"));
            assert_eq!(effective.base_generation, shared.base_generation);
            assert_eq!(shared.value_at(day), Some(&json!(100)));
            assert_eq!(shared.source_of(day), Some("fleet"));
            assert_eq!(effective.value_at(day), Some(&json!(after)));
            assert_eq!(effective.source_of(day), Some(source));
            for show in [&effective, &shared] {
                assert_eq!(show.value_at(month), Some(&json!(1000)));
                assert_eq!(show.source_of(month), Some("fleet"));
            }
            let plan = sample(&file("plan"));
            let typed: ConfigControlResponse =
                serde_json::from_value(plan["reply"].clone()).unwrap();
            let ConfigControlResponse::Plan { view } = typed else {
                panic!("not a plan")
            };
            let decoded = plan_of(view).unwrap();
            assert_eq!(decoded, decode_plan(&bytes(&plan["reply"])).unwrap());
            let [change] = decoded.fields.as_slice() else {
                panic!("only the day changed")
            };
            assert_eq!(change.path, day);
            assert_eq!(change.old.as_ref(), Some(&json!(before)));
            assert_eq!(change.new.as_ref(), Some(&json!(after)));
            assert_eq!(change.new_source.as_deref(), Some(source));
            check_setting_status(&file("status"), day, 10, status);
            check_setting_status(&file("status"), month, 10, "applied");
        }
    }

    /// What CortexKit service 0.25.37 said of modules and their settings is
    /// now part of the tagged `config-settings-v1` set itself: its module
    /// reads, watch states, safety marks and plans read through the same
    /// decoders.
    #[test]
    fn the_service_0_25_37_forms_read_through_the_settings_readers() {
        for name in [
            "modules.reply.json",
            "modules.declaration-error.reply.json",
            "modules.view-problems.reply.json",
            "pending-both-modules.reply.json",
            "pending-capture-modules.reply.json",
            "pending-edit-modules.reply.json",
        ] {
            let rows = decode_modules(&bytes(&sample(name)))
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(!rows.modules.is_empty(), "{name}");
        }
        for name in [
            "project-watch.drop.resync.json",
            "project-watch.resync.json",
            "watch.declaration-error.resync.json",
        ] {
            assert!(
                matches!(
                    decode_watch(&bytes(&sample(name))).unwrap(),
                    Some(WatchEvent::Resync(_))
                ),
                "{name}"
            );
        }
        let schema = decode_schema(&bytes(&sample("schema-safety-marks.reply.json"))).unwrap();
        let marked = schema
            .fields
            .iter()
            .filter(|field| field.annotations.contains_key("x-ck-safety"))
            .count();
        assert_eq!(marked, 6, "the daemon's six safety-marked settings");
        // Plans of the new kinds are plans, also with words for each change.
        for name in ["plan-edit-ordinary.json", "plan-field-texts.json"] {
            let plan: Value = sample(name);
            assert!(decode_plan(&bytes(&plan["reply"])).is_ok(), "{name}");
        }
        // A project whose file has lines this version doesn't use still shows.
        let shown: Value = sample("project-show-left-out.json");
        let shown = decode_show(&bytes(&shown["reply"])).unwrap();
        assert!(!shown.notes.is_empty());
    }

    #[test]
    fn all_sample_bodies_decode() {
        let modules = decode_modules(&bytes(&sample("modules.reply.json"))).unwrap();
        assert!(modules.stamped);
        let [daemon, row] = modules.modules.as_slice() else {
            panic!("expected the Daemon and Sample reader rows");
        };
        assert_eq!(daemon.module_id, "daemon");
        assert_eq!(daemon.display_name.as_deref(), Some("CortexKit service"));
        assert_eq!(daemon.status, Status::Adopted);
        assert_eq!(row.module_id, "sample-reader");
        assert_eq!(row.display_name.as_deref(), Some("Sample reader"));
        assert!(row.gated);
        assert_eq!(row.status, Status::PendingActivation);
        assert_eq!(row.approved_generation, Some(1));
        assert_eq!(row.active_generation, None);
        assert_eq!(row.pending_plan, None);
        let schema = decode_schema(&bytes(&sample("schema.reply.json"))).unwrap();
        assert_eq!(schema.module_id, row.module_id);
        assert_eq!(Some(&schema.schema_digest), row.schema_digest.as_ref());
        assert_eq!(schema.raw, sample("schema.reply.json")["schema"]);
        assert_eq!(
            schema
                .fields
                .iter()
                .map(|f| f.pointer.as_str())
                .collect::<Vec<_>>(),
            ["/credential", "/group", "/limit"]
        );
        assert_eq!(schema.fields[0].ck_kind.as_deref(), Some("credential_ref"));
        assert!(schema.fields[0].required);
        assert_eq!(schema.fields[0].layers, ["user"]);
        assert_eq!(schema.fields[0].apply.as_deref(), Some("live"));
        assert_eq!(schema.fields[1].children[0].pointer, "/group/enabled");
        assert_eq!(schema.fields[1].children[0].kind, FieldKind::Boolean);
        assert_eq!(schema.fields[1].children[0].default, Some(json!(false)));
        assert_eq!(schema.fields[2].kind, FieldKind::Integer);
        assert_eq!(schema.fields[2].default, Some(json!(2)));
        for name in ["show.reply.json", "show-default.reply.json"] {
            let show = decode_show(&bytes(&sample(name))).unwrap();
            assert_eq!(show.module_id, row.module_id);
            assert_eq!(show.base_generation, 1);
            assert!(show.stamped);
            assert_eq!(show.default_of("/limit"), Some(&json!(2)));
        }
        assert!(matches!(
            decode_watch(&bytes(&sample("watch.resync.json"))).unwrap(),
            Some(WatchEvent::Resync(_))
        ));
        assert!(matches!(
            decode_watch(&bytes(&sample("watch.change.json"))).unwrap(),
            Some(WatchEvent::Change {
                status: Status::Adopted,
                ..
            })
        ));
        for name in ["plan-edit.json", "plan-refused.json", "plan-get.json"] {
            let exchange = sample(name);
            let plan = decode_plan(&bytes(&exchange["reply"])).unwrap();
            assert_eq!(plan.raw, exchange["reply"]["view"]);
            assert_eq!(plan.base_revision, 0);
            assert!(plan.unstamped);
            assert_eq!(plan.transitions.len(), 1);
            assert_eq!(plan.transitions[0].module_id, "demo");
            assert_eq!(plan.transitions[0].transition, "live");
            assert!(!plan.transitions[0].waits_for_daemon_restart);
            assert!(!plan.transitions[0].waits_for_next_start);
        }
    }

    #[test]
    fn daemon_schema_safety_marks_are_annotations_not_settings() {
        let schema = decode_schema(&bytes(&sample("schema-safety-marks.reply.json"))).unwrap();
        let modules = decode_modules(&bytes(&sample("modules.reply.json"))).unwrap();
        let daemon = &modules.modules[0];
        assert_eq!(schema.module_id, daemon.module_id);
        assert_eq!(Some(&schema.schema_digest), daemon.schema_digest.as_ref());
        // Six settings carry the `x-ck-safety` mark. The daemon schema also
        // holds unmarked settings (such as `proxy` and `question_details`),
        // which decode beside them as ordinary settings.
        let marked: Vec<_> = schema
            .fields
            .iter()
            .filter(|field| field.annotations.contains_key("x-ck-safety"))
            .collect();
        assert_eq!(marked.len(), 6);
        assert_eq!(
            marked
                .iter()
                .map(|field| field.pointer.as_str())
                .collect::<Vec<_>>(),
            [
                "/confirm_module_control",
                "/confirm_update_undo",
                "/dangerous_from_terminal",
                "/routine_actions",
                "/screen_reader_actions",
                "/settings_changes"
            ]
        );
        for field in marked {
            assert_eq!(field.apply.as_deref(), Some("live"));
            assert!(field.children.is_empty());
            assert!(!matches!(field.kind, FieldKind::Unknown(_)));
            assert!(field.annotations["x-ck-safety"]["locked"]["line"].is_string());
        }
    }

    /// The app reads replies through subc-client-rs's typed calls, which
    /// decode them into subc-control's types. Read back from those types,
    /// every sample reads exactly as its own bytes do, so the decoders the
    /// samples pin are the ones live replies go through.
    #[test]
    fn replies_read_alike_through_the_typed_calls() {
        let typed =
            |name: &str| -> ConfigControlResponse { serde_json::from_value(sample(name)).unwrap() };
        let ConfigControlResponse::Modules { modules, stamped } = typed("modules.reply.json")
        else {
            panic!("not a modules reply")
        };
        assert_eq!(
            modules_of(modules, stamped).unwrap(),
            decode_modules(&bytes(&sample("modules.reply.json"))).unwrap()
        );
        for stem in [
            "schema",
            "schema-setting-levels",
            "schema-titled-values",
            "schema-dependencies",
            "schema-fleet",
            "schema-safety-marks",
        ] {
            let name = format!("{stem}.reply.json");
            let ConfigControlResponse::Schema {
                module_id,
                schema_digest,
                schema,
                dependencies,
                ..
            } = typed(&name)
            else {
                panic!("not a schema reply: {name}")
            };
            assert_eq!(
                serde_json::to_value(ConfigControlRequest::Schema {
                    module_id: module_id.clone()
                })
                .unwrap(),
                sample(&format!("{stem}.request.json")),
                "the request for {name}"
            );
            let bare = decode_schema(&bytes(&sample(&name))).unwrap();
            assert_eq!(
                schema_of(ConfigSchemaResponse {
                    module_id,
                    schema_digest,
                    schema,
                    dependencies,
                })
                .unwrap(),
                bare,
                "{name}"
            );
        }
        for name in [
            "show.reply.json",
            "show-default.reply.json",
            "show.file-error.reply.json",
            "show-map-keys.reply.json",
            "show-dependencies.reply.json",
            "show-dependencies-satisfied.reply.json",
            "pending-capture-show.reply.json",
            "pending-edit-show.reply.json",
            "pending-both-show.reply.json",
            "show-update.reply.json",
            "show-update.kept.reply.json",
            "show-update.new.reply.json",
            "show-update.replaced.reply.json",
            "show-update.waiting.reply.json",
        ] {
            let ConfigControlResponse::Show {
                module_id,
                project_id,
                through,
                stamped,
                base_generation,
                effective,
                sources,
                layers,
                file_error,
                pending_plan,
                declaration_pending,
                dependencies,
                ..
            } = typed(name)
            else {
                panic!("not a show reply: {name}")
            };
            let reply = ConfigShowResponse {
                module_id,
                project_id,
                through,
                stamped,
                base_generation,
                effective,
                sources,
                layers,
                pending_plan,
                file_error,
                declaration_pending,
                dependencies,
            };
            let mut bare = decode_show(&bytes(&sample(name))).unwrap();
            // The published reply type doesn't carry these yet, so only the
            // reply as sent has them.
            bare.notes.clear();
            assert_eq!(show_of(reply).unwrap(), bare, "{name}");
        }
        // The workspace card sample is only a display projection, not a full reply.
        for (name, unstamped) in [
            ("plan-edit.json", true),
            ("plan-edit-opaque-json-first.json", true),
            ("plan-edit-opaque-json-amount.json", true),
            ("plan-edit-opaque-json-no-default.json", true),
            ("plan-edit-titled-values.json", true),
            ("plan-get.json", true),
            ("plan-refused.json", true),
            ("plan-refused-titled-values.json", true),
            ("project-plan-apply-kind.json", true),
            ("project-plan-capture.json", false),
            ("project-plan-credentials.json", true),
            ("project-plan-edit.json", true),
            ("project-plan-edit-project.json", false),
            ("project-plan-edit-project-remove.json", false),
            ("project-plan-root-refusals.json", false),
            ("settings-card-open.json", false),
        ] {
            assert_eq!(
                plan_through_both_paths(name, plan_sample_reply(name)).unstamped,
                unstamped,
                "{name}"
            );
        }
        let mut legacy = plan_sample_reply("plan-edit.json");
        legacy["view"].as_object_mut().unwrap().remove("unstamped");
        assert!(!plan_through_both_paths("plan-edit.json without a view flag", legacy).unstamped);
        for name in [
            "watch.resync.json",
            "pending-capture-watch.resync.json",
            "watch.declaration-error.resync.json",
            "watch.change.json",
            "watch.file-error.json",
            "project-watch.resync.json",
            "project-watch.change.json",
            "project-watch.drop.resync.json",
            "watch.view-problems.resync.json",
        ] {
            let event: ConfigWatchResponse = serde_json::from_value(sample(name)).unwrap();
            assert_eq!(
                watch_of(event.event).unwrap(),
                decode_watch(&bytes(&sample(name))).unwrap(),
                "{name}"
            );
        }
    }

    /// The typed call sends the person's edits as the samples' requests do:
    /// a set on their own layer, a workspace edit, and setting or removing
    /// an override on one project without editing the workspace.
    #[test]
    fn edits_are_sent_as_the_samples_send_them() {
        assert_eq!(
            plan_request(
                &[edit(EditAction::Set(json!(4)))],
                BTreeMap::from([("demo".into(), 0)]),
            ),
            sample("plan-edit.json")["request"]
        );
        let workspace = Edit {
            module_id: "a".into(),
            layer: "workspace".into(),
            workspace_id: Some("W".into()),
            ..edit(EditAction::Set(json!(8)))
        };
        assert_eq!(
            plan_request(&[workspace], BTreeMap::from([("a".into(), 0)])),
            sample("project-plan-edit.json")["request"]
        );
        for (name, action) in [
            ("project-plan-edit-project.json", EditAction::Set(json!(8))),
            ("project-plan-edit-project-remove.json", EditAction::Remove),
        ] {
            let change = Edit {
                module_id: "a".into(),
                layer: "project".into(),
                project_id: Some("A".into()),
                ..edit(action)
            };
            assert_eq!(
                plan_request(&[change], BTreeMap::from([("a".into(), 2)])),
                sample(name)["request"],
                "{name}"
            );
        }
        for (name, value) in [
            ("plan-edit-titled-values.json", "allow"),
            ("plan-refused-titled-values.json", "outside"),
        ] {
            let change = Edit {
                path: "/flow_install/self".into(),
                ..edit(EditAction::Set(json!(value)))
            };
            assert_eq!(
                plan_request(&[change], BTreeMap::from([("demo".into(), 0)])),
                sample(name)["request"],
                "{name}"
            );
        }
    }

    /// A settings file Subconscious can't read is said beside the settings
    /// last approved, which stay in effect, and a later change without it
    /// says the file reads again.
    #[test]
    fn a_settings_file_that_cant_be_read_is_said() {
        let show = decode_show(&bytes(&sample("show.file-error.reply.json"))).unwrap();
        let error = show.file_error.as_ref().unwrap();
        assert_eq!(error.code, "value_invalid");
        assert!(error.message.starts_with("configuration must be JSON"));
        assert_eq!(
            show.value_at("/limit"),
            Some(&json!(4)),
            "approved values stay"
        );
        let mut modules = decode_modules(&bytes(&sample("modules.reply.json"))).unwrap();
        assert_eq!(sample_reader(&modules).file_error, None);
        let broken = decode_watch(&bytes(&sample("watch.file-error.json")))
            .unwrap()
            .unwrap();
        modules.apply(broken);
        assert_eq!(
            sample_reader(&modules)
                .file_error
                .as_ref()
                .map(|e| e.code.as_str()),
            Some("value_invalid")
        );
        let mended = decode_watch(&bytes(&sample("watch.change.json")))
            .unwrap()
            .unwrap();
        modules.apply(mended);
        assert_eq!(sample_reader(&modules).file_error, None);
    }

    #[test]
    fn unknown_status_keeps_raw_text() {
        let decoded = serde_json::from_value::<Status>(json!("future_status"));
        assert_eq!(decoded.ok(), Some(Status::Other("future_status".into())));
        let mut value = sample("modules.reply.json");
        value["modules"][1]["status"] = json!("future_status");
        let decoded = decode_modules(&bytes(&value)).unwrap();
        assert_eq!(decoded.modules.len(), 2);
        assert_eq!(
            sample_reader(&decoded).status,
            Status::Other("future_status".into())
        );
    }

    #[test]
    fn unreadable_module_row_leaves_readable_neighbours() {
        let mut value = sample("modules.reply.json");
        let row = value["modules"][0].clone();
        value["modules"] = json!([row, {"module_id": "broken", "gated": "yes"}, row]);
        let decoded = decode_modules(&bytes(&value)).unwrap();
        assert_eq!(decoded.modules.len(), 2);
        assert_eq!(decoded.modules[0], decoded.modules[1]);
        value.as_object_mut().unwrap().remove("modules");
        assert!(decode_modules(&bytes(&value)).is_err());
    }

    /// Only a file capture is advertised as pending. The editor's own
    /// plan must stay distinct even while both exist for the same module.
    #[test]
    fn pending_plan_names_only_a_change_made_in_the_file() {
        let capture = "pending-capture-plan.json";
        let capture = plan_through_both_paths(capture, plan_sample_reply(capture));
        let edit = "pending-edit-plan.json";
        let edit = plan_through_both_paths(edit, plan_sample_reply(edit));
        assert_ne!(capture.digest, edit.digest);
        let edit_plan = "/plan/changeset/apply_plan/edit_plan";
        assert!(capture.raw.pointer(edit_plan).is_none());
        assert!(edit.raw.pointer(edit_plan).is_some_and(Value::is_object));

        for (case, expected) in [
            ("capture", Some(&capture.digest)),
            ("edit", None),
            ("both", Some(&capture.digest)),
        ] {
            let list = sample(&format!("pending-{case}-modules.reply.json"));
            let mut rows = decode_modules(&bytes(&list)).unwrap();
            let ConfigControlResponse::Modules { modules, stamped } =
                serde_json::from_value(list).unwrap()
            else {
                panic!("expected a modules reply")
            };
            assert_eq!(modules_of(modules, stamped).unwrap(), rows, "{case}");
            let shown =
                decode_show(&bytes(&sample(&format!("pending-{case}-show.reply.json")))).unwrap();
            assert_eq!(
                sample_reader(&rows).pending_plan.as_ref(),
                expected,
                "{case}"
            );
            assert_eq!(shown.pending_plan.as_ref(), expected, "{case}");
            if case == "edit" {
                let event = decode_watch(&bytes(&sample("pending-capture-watch.resync.json")))
                    .unwrap()
                    .unwrap();
                assert!(rows.apply(event));
                assert_eq!(
                    sample_reader(&rows).pending_plan.as_ref(),
                    Some(&capture.digest)
                );
            }
        }
    }

    #[test]
    fn resync_replaces_all_state() {
        let mut value = sample("modules.reply.json");
        value["stamped"] = json!(false);
        value["modules"][1]["module_id"] = json!("old-module");
        let mut held = decode_modules(&bytes(&value)).unwrap();
        held.apply(
            decode_watch(&bytes(&sample("watch.resync.json")))
                .unwrap()
                .unwrap(),
        );
        // This watch asks only for the sample reader, so the daemon row leaves too.
        let mut expected = decode_modules(&bytes(&sample("modules.reply.json"))).unwrap();
        expected
            .modules
            .retain(|row| row.module_id == "sample-reader");
        assert_eq!(held, expected);
    }

    #[test]
    fn change_updates_only_held_row_and_clears_optional_state() {
        let mut value = sample("modules.reply.json");
        value["modules"][1]["status_reason"] = json!("waiting");
        value["modules"][1]["pending_plan"] = json!("old-plan");
        let mut held = decode_modules(&bytes(&value)).unwrap();
        let untouched = held.modules[0].clone();
        held.apply(
            decode_watch(&bytes(&sample("watch.change.json")))
                .unwrap()
                .unwrap(),
        );
        let row = sample_reader(&held);
        assert_eq!(row.status, Status::Adopted);
        assert_eq!(row.approved_generation, Some(1));
        assert_eq!(row.active_generation, Some(1));
        assert_eq!(row.display_name.as_deref(), Some("Sample reader"));
        assert_eq!(row.status_reason, None);
        assert_eq!(row.pending_plan, None);
        assert_eq!(held.modules[0], untouched);
        let before = held.clone();
        let mut unknown = sample("watch.change.json");
        unknown["module_id"] = json!("not-held");
        held.apply(decode_watch(&bytes(&unknown)).unwrap().unwrap());
        assert_eq!(held, before);
        assert_eq!(decode_watch(br#"{"event":"future_event"}"#).unwrap(), None);
    }

    #[test]
    fn show_uses_approved_effective_and_default_documents_without_merging() {
        let mut value = sample("show.reply.json");
        value["layers"][1]["document"]["limit"] = json!(99);
        value["sources"]["/limit"] = json!("future_layer");
        let show = decode_show(&bytes(&value)).unwrap();
        assert_eq!(show.value_at("/limit"), Some(&json!(4)));
        assert_eq!(show.default_of("/limit"), Some(&json!(2)));
        assert_eq!(show.source_of("/limit"), Some("future_layer"));
        assert_eq!(show.default_of("/credential"), None);
        assert_eq!(show.value_at("/absent"), None);
        assert_eq!(show.source_of("/absent"), None);
        let defaults = decode_show(&bytes(&sample("show-default.reply.json"))).unwrap();
        assert_eq!(defaults.through.as_deref(), Some("default"));
        assert_eq!(defaults.value_at("/group/enabled"), Some(&json!(false)));
        assert_eq!(defaults.source_of("/group/enabled"), Some("default"));
    }

    #[test]
    fn plan_edit_request_matches_sample() {
        let request = plan_request(
            &[edit(EditAction::Set(json!(4)))],
            BTreeMap::from([("demo".into(), 0)]),
        );
        assert_eq!(request, sample("plan-edit.json")["request"]);
    }

    #[test]
    fn reset_removes_key_without_setting_null() {
        let request = plan_request(
            &[edit(EditAction::Remove)],
            BTreeMap::from([("demo".into(), 0)]),
        );
        assert_eq!(
            request,
            json!({"op": "config.plan", "base_generations":{"demo":0},
            "edits":[{"module_id":"demo", "layer":"user", "path":"/limit", "remove":true}]})
        );
        assert!(request["edits"][0].get("set").is_none());
    }

    #[test]
    fn plan_fields_are_the_daemons_canonical_diff() {
        let plan = decode_plan(&bytes(&sample("plan-edit.json")["reply"])).unwrap();
        assert!(plan.can_apply());
        assert_eq!(plan.short_digest, "6590e0aa80fbbd3a");
        assert_eq!(
            plan.fields,
            vec![ChangedField {
                module_id: "demo".into(),
                project_id: None,
                path: "/limit".into(),
                old: Some(json!(1)),
                new: Some(json!(4)),
                old_source: Some("user".into()),
                new_source: Some("user".into()),
                apply: "live".into(),
                reasons: vec![],
            }]
        );
        assert_eq!(
            plan,
            decode_plan(&bytes(&sample("plan-get.json")["reply"])).unwrap()
        );
    }

    /// A change to a setting that only new sessions read reaches the review
    /// with its own apply class, through the typed reply as through the raw one.
    #[test]
    fn a_new_sessions_change_keeps_its_apply_class() {
        let name = "plan-edit-new-sessions.json";
        let plan = plan_through_both_paths(name, plan_sample_reply(name));
        assert!(plan.can_apply());
        assert_eq!(
            plan.fields
                .iter()
                .map(|field| (field.path.as_str(), field.apply.as_str()))
                .collect::<Vec<_>>(),
            [("/default_model", "new_sessions")]
        );
    }

    fn plan_sample_reply(name: &str) -> Value {
        let exchange = sample(name);
        match exchange.get("plan_get_view") {
            Some(view) => json!({ "op": "config.plan_get", "view": view }),
            None => exchange["reply"].clone(),
        }
    }

    fn plan_through_both_paths(name: &str, reply: Value) -> PlanView {
        let typed: ConfigControlResponse =
            serde_json::from_value(reply.clone()).unwrap_or_else(|error| panic!("{name}: {error}"));
        let (ConfigControlResponse::Plan { view } | ConfigControlResponse::PlanGet { view }) =
            typed
        else {
            panic!("not a plan reply: {name}")
        };
        let raw = decode_plan(&bytes(&reply)).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(plan_of(view).unwrap(), raw, "{name}");
        raw
    }

    #[test]
    fn an_opaque_list_edit_reports_the_whole_value_even_on_first_add() {
        let rules = |amount: u64| {
            json!([{
                "id": "preview-1", "category": "illustration", "amount_nanos": amount,
            }])
        };
        for (name, path, source, before, after) in [
            (
                "plan-edit-opaque-json-first.json",
                "/preview_rules",
                "default",
                json!([]),
                rules(2_000_000_000),
            ),
            (
                "plan-edit-opaque-json-amount.json",
                "/preview_rules",
                "user",
                rules(2_000_000_000),
                rules(3_000_000_000),
            ),
            (
                "plan-edit-opaque-json-no-default.json",
                "/budget/rules",
                "default",
                Value::Null,
                json!([{"category":"illustration", "limit":2}]),
            ),
        ] {
            let change = Edit {
                path: path.into(),
                ..edit(EditAction::Set(after.clone()))
            };
            assert_eq!(
                plan_request(&[change], BTreeMap::from([("demo".into(), 0)])),
                sample(name)["request"],
                "{name}"
            );
            let plan = plan_through_both_paths(name, plan_sample_reply(name));
            assert!(plan.can_apply());
            let [field] = &plan.fields[..] else {
                panic!("expected one whole-array change for {name}")
            };
            assert_eq!(field.module_id, "demo");
            assert_eq!(field.path, path);
            assert_eq!(field.old_source.as_deref(), Some(source));
            assert_eq!(field.old.as_ref(), Some(&before));
            assert_eq!(field.new_source.as_deref(), Some("user"));
            assert_eq!(field.new.as_ref(), Some(&after));
        }
    }

    #[test]
    fn a_plan_without_an_edit_plan_keeps_its_fields_and_refusals() {
        let reply = plan_sample_reply("settings-card-open.json");
        assert!(
            reply["view"]["plan"]["changeset"]["apply_plan"]
                .get("edit_plan")
                .is_none()
        );
        let plan = decode_plan(&bytes(&reply)).unwrap();
        assert!(!plan.unstamped);
        assert_eq!(plan.fields[0].path, "/limit");
        assert!(plan.refusals.is_empty());

        let reply = plan_sample_reply("project-plan-apply-kind.json");
        let plan = decode_plan(&bytes(&reply)).unwrap();
        assert!(plan.unstamped);
        assert_eq!(plan.refusals[0].code, "project_apply_kind_unsupported");
        assert!(plan.transitions.is_empty());
    }

    #[test]
    fn a_plan_reads_unstamped_from_the_view_not_the_edit_plan() {
        let mut reply = plan_sample_reply("plan-edit.json");
        reply["view"]["plan"]["changeset"]["apply_plan"]["edit_plan"]["unstamped"] = json!(false);
        assert!(plan_through_both_paths("plan with conflicting edit flag", reply).unstamped);
    }

    #[test]
    fn refused_plan_cannot_apply() {
        let plan = decode_plan(&bytes(&sample("plan-refused.json")["reply"])).unwrap();
        assert!(
            !plan.can_apply(),
            "the daemon's refused sample must not be applicable"
        );
        assert_eq!(
            plan.refusals,
            vec![Refusal {
                module_id: "demo".into(),
                path: "/limit".into(),
                code: "value_invalid".into(),
                message: "must be a whole number".into(),
            }]
        );
    }

    /// A module may declare that it has no settings at all. Its schema is an
    /// object with an empty `properties`, which reads as a page with no
    /// fields and not as a schema that can't be read.
    #[test]
    fn a_declared_module_with_no_settings_reads_as_no_fields() {
        let schema = decode_schema(&bytes(&sample("schema-empty.reply.json"))).unwrap();
        assert_eq!(schema.module_id, "sample-empty");
        assert!(schema.fields.is_empty());
        assert_eq!(schema.raw["title"], "Sample module without settings");
    }

    #[test]
    fn a_review_cannot_silently_drop_every_refusal() {
        for name in [
            "plan-refused.json",
            "project-plan-credentials.json",
            "project-plan-apply-kind.json",
            "project-plan-root-refusals.json",
        ] {
            let original = plan_sample_reply(name);
            let plan = plan_through_both_paths(name, original.clone());
            assert!(!plan.can_apply());
            assert_eq!(
                plan.refusals.len(),
                original["view"]["refusals"].as_array().unwrap().len()
            );
            for empty in [None, Some(json!([]))] {
                let mut reply = original.clone();
                let public = reply["view"].as_object_mut().unwrap();
                if let Some(empty) = empty {
                    public.insert("refusals".into(), empty);
                } else {
                    public.shift_remove("refusals");
                }
                let ConfigControlResponse::Plan { view } =
                    serde_json::from_value(reply.clone()).unwrap()
                else {
                    panic!("expected a plan: {name}")
                };
                assert!(decode_plan(&bytes(&reply)).is_err(), "raw: {name}");
                assert!(plan_of(view).is_err(), "typed: {name}");
            }
        }
    }

    #[test]
    fn only_public_refusals_supply_the_messages_and_an_empty_list_can_be_omitted() {
        let mut reply = plan_sample_reply("plan-refused.json");
        // A refusal added by the daemon itself needs no corresponding
        // module refusal. Only the public list supplies the explanation.
        reply["view"]["plan"]["changeset"]["apply_plan"]["edit_refusals"] = json!([]);
        let public_only = plan_through_both_paths("additional refusal", reply.clone());
        assert!(!public_only.can_apply());
        assert_eq!(public_only.refusals[0].code, "value_invalid");
        reply["view"].as_object_mut().unwrap().remove("refusals");
        let plan = decode_plan(&bytes(&reply)).unwrap();
        assert!(plan.can_apply());
        assert!(plan.refusals.is_empty());
        reply["view"]["refusals"] = json!([]);
        assert!(decode_plan(&bytes(&reply)).unwrap().can_apply());
        reply["view"]["refusals"] = json!("broken");
        assert!(decode_plan(&bytes(&reply)).is_err());
    }

    #[test]
    fn schema_walk_preserves_order_escapes_pointers_and_sorts_siblings_stably() {
        let reply = br#"{"module_id":"demo","schema_digest":"sha256:test","schema":{
            "properties": {
                "z": {"type":"integer"},
                "a": {"type":"string"},
                "ordered": {"type":"object","x-ck-order":2,"properties":{
                    "later":{"type":"number","x-ck-order":4},
                    "a/b~c":{"type":"boolean","x-ck-order":-1},
                    "tie":{"type":"string","x-ck-order":4}
                }},
                "first":{"type":"array","x-ck-order":-1},
                "last":{"type":"object","x-ck-order":2}
            }
        }}"#;
        let schema = decode_schema(reply).unwrap();
        assert_eq!(
            schema
                .fields
                .iter()
                .map(|f| f.pointer.as_str())
                .collect::<Vec<_>>(),
            ["/first", "/ordered", "/last", "/z", "/a"]
        );
        assert_eq!(schema.fields[0].kind, FieldKind::Array);
        assert_eq!(
            schema.fields[1]
                .children
                .iter()
                .map(|f| f.pointer.as_str())
                .collect::<Vec<_>>(),
            ["/ordered/a~1b~0c", "/ordered/later", "/ordered/tie"]
        );
        assert_eq!(schema.fields[1].children[1].kind, FieldKind::Number);
        assert_eq!(schema.fields[4].kind, FieldKind::String);
    }

    #[test]
    fn schema_metadata_and_open_annotations_survive() {
        let field = field(
            &json!({
                "type":"future_type", "title":"Title", "description":"Help", "default":null,
                "x-ck-kind":"future_picker", "x-ck-layers":["user", "future_layer"],
                "x-ck-apply":"future_apply", "x-ck-required":true, "x-ck-section":"Advanced",
                "x-ck-order":-2, "deprecated":true, "enum":[1, "two"], "minimum":0.5, "maximum":9
            }),
            "/setting".into(),
        )
        .unwrap();
        assert_eq!(field.kind, FieldKind::Unknown("future_type".into()));
        assert_eq!(field.declared_types, None);
        assert_eq!(field.title.as_deref(), Some("Title"));
        assert_eq!(field.description.as_deref(), Some("Help"));
        assert_eq!(field.default, Some(Value::Null));
        assert_eq!(field.ck_kind.as_deref(), Some("future_picker"));
        assert_eq!(field.layers, ["user", "future_layer"]);
        assert_eq!(field.apply.as_deref(), Some("future_apply"));
        assert!(field.required);
        assert!(field.deprecated);
        assert_eq!(field.section.as_deref(), Some("Advanced"));
        assert_eq!(field.order, Some(-2));
        assert_eq!(field.choices, [json!(1), json!("two")]);
        assert_eq!(field.minimum, Some(0.5));
        assert_eq!(field.maximum, Some(9.0));
        assert!(field.children.is_empty());
        let absent = super::field(&json!({"type":"string"}), "/empty".into()).unwrap();
        assert_eq!(absent.default, None);
        assert_eq!(absent.minimum, None);
        assert_eq!(absent.maximum, None);
        assert!(!absent.required);
        assert!(!absent.deprecated);
    }

    #[test]
    fn schema_rules_keep_nested_constraints_and_overlapping_map_signatures() {
        let schema = json!({
            "type": "object",
            "required": ["named"],
            "properties": {
                "named": {
                    "type": "array", "minItems": 1, "maxItems": 3,
                    "items": {
                        "type": "object", "required": ["$/a~b"],
                        "properties": {
                            "$/a~b": {
                                "type": ["string", "null"], "pattern": "[A-Z]+", "minLength": 2,
                                "maxLength": 5, "enum": ["AB", null], "x-ck-future": {"policy": "other"}
                            }
                        }
                    }
                }
            },
            "additionalProperties": {
                "type": "object", "properties": {"$schema": {"type": "string"}}
            },
            "patternProperties": {
                "^id-": {"type": "number", "minimum": 0, "maximum": 10,
                         "exclusiveMinimum": 0.5, "exclusiveMaximum": 9.5},
                "-enabled$": {"type": "boolean"}
            }
        });
        let map = field(&schema, "/map".into()).unwrap();
        assert_eq!(map.required_properties, ["named"]);
        assert!(
            !map.required,
            "required members don't mark the field for setup"
        );
        let list = &map.children[0];
        assert_eq!(list.pointer, "/map/named");
        assert_eq!((list.min_items, list.max_items), (Some(1), Some(3)));
        let item = list.items.as_deref().unwrap();
        assert_eq!(item.pointer, "");
        assert_eq!(item.required_properties, ["$/a~b"]);
        let member = &item.children[0];
        assert_eq!(member.pointer, "/$~1a~0b");
        assert_eq!(
            member.declared_types,
            Some(vec![JsonType::String, JsonType::Null])
        );
        assert_eq!(member.pattern.as_deref(), Some("[A-Z]+"));
        assert_eq!((member.min_length, member.max_length), (Some(2), Some(5)));
        assert_eq!(member.choices, [json!("AB"), Value::Null]);
        assert_eq!(
            member.annotations["x-ck-future"],
            json!({"policy": "other"})
        );

        let extra = map.additional_properties.as_deref().unwrap();
        assert_eq!(extra.pointer, "");
        assert_eq!(extra.children[0].pointer, "/$schema");
        assert_eq!(
            extra.children[0].declared_types,
            Some(vec![JsonType::String])
        );
        assert_eq!(map.pattern_properties.len(), 2);
        let id = &map.pattern_properties["^id-"];
        assert_eq!(id.pointer, "");
        assert_eq!((id.minimum, id.maximum), (Some(0.0), Some(10.0)));
        assert_eq!(
            (id.exclusive_minimum, id.exclusive_maximum),
            (Some(0.5), Some(9.5))
        );
        assert_eq!(map.pattern_properties["-enabled$"].kind, FieldKind::Boolean);

        let opaque = field(
            &json!({"type": ["string", "new_type"], "x-ck-kind": "json"}),
            "/opaque".into(),
        )
        .unwrap();
        assert_eq!(opaque.kind, FieldKind::Json);
        assert_eq!(
            opaque.declared_types, None,
            "don't enforce only part of an unknown union"
        );
    }

    #[test]
    fn the_aft_schema_keeps_a_choice_map_and_a_text_map() {
        let schema =
            decode_schema(fixture_bytes!("aft-config-schema/config.schema.aft.json")).unwrap();
        let checker = field_at(&schema.fields, "/checker");
        let bash = field_at(&schema.fields, "/bash");
        let env = field_at(&bash.children, "/bash/env");
        for map in [checker, env] {
            assert_eq!(map.kind, FieldKind::Object);
            assert!(map.children.is_empty());
            assert!(map.additional_properties.is_none());
            assert_eq!(map.pattern_properties.len(), 1);
            assert_eq!(map.pattern_properties["^.+$"].kind, FieldKind::String);
        }
        assert_eq!(
            checker.pattern_properties["^.+$"].choices,
            [
                json!("tsc"),
                json!("tsgo"),
                json!("biome"),
                json!("pyright"),
                json!("ruff"),
                json!("cargo"),
                json!("go"),
                json!("staticcheck"),
                json!("none"),
            ]
        );
        assert!(env.pattern_properties["^.+$"].choices.is_empty());
    }

    fn field_at<'a>(fields: &'a [Field], pointer: &str) -> &'a Field {
        fields
            .iter()
            .find(|field| field.pointer == pointer)
            .unwrap_or_else(|| panic!("missing {pointer}"))
    }

    fn census_fields(body: &[u8]) -> Result<Vec<Field>, serde_json::Error> {
        // These fixtures contain schema objects without the config.schema reply envelope.
        let schema: Value = serde_json::from_slice(body)?;
        assert_eq!(schema["type"], "object");
        properties(&schema, None)
    }

    #[test]
    fn every_pinned_census_schema_decodes() {
        let census =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/settings-census");
        let mut count = 0;
        for file in fs::read_dir(census).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_name().unwrap().to_str().unwrap();
            if !name.ends_with(".schema.json") {
                continue;
            }
            census_fields(&fs::read(&path).unwrap())
                .unwrap_or_else(|error| panic!("{name}: {error}"));
            count += 1;
        }
        assert_eq!(count, 16, "AFT is pinned in its own fixture directory");
    }

    #[test]
    fn census_maps_keep_nested_members_items_and_constraints() {
        let fields = census_fields(fixture_bytes!("settings-census/striatum.schema.json")).unwrap();
        let consumers = field_at(&fields, "/consumers");
        let consumer = &consumers.pattern_properties[r"^\S+$"];
        let ladder = field_at(&consumer.children, "/ladder");
        assert_eq!(ladder.kind, FieldKind::Array);
        assert_eq!(ladder.items.as_deref().unwrap().kind, FieldKind::String);
        assert_eq!(
            ladder
                .annotations
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["x-ck-apply", "x-ck-layers", "x-ck-required"]
        );
        let projects = field_at(&consumer.children, "/projects");
        assert_eq!(projects.default, Some(json!({})));
        assert_eq!(
            projects
                .annotations
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            ["x-ck-apply", "x-ck-layers"]
        );
        let project = &projects.pattern_properties["^.+$"];
        assert_eq!(project.required_properties, ["pin"]);
        assert_eq!(field_at(&project.children, "/pin").kind, FieldKind::String);
        assert!(project.additional_properties.is_none());

        let fields =
            census_fields(fixture_bytes!("settings-census/magic-context.schema.json")).unwrap();
        let percentage = field_at(&fields, "/execute_threshold_percentage");
        assert_eq!(percentage.default, Some(json!({"default": 65})));
        assert!(
            percentage.children.is_empty(),
            "default is a map key, not a named member"
        );
        assert!(percentage.additional_properties.is_none());
        let threshold = &percentage.pattern_properties[r"^(default|[^\s/]+(/\S+)?)$"];
        assert_eq!(threshold.declared_types, Some(vec![JsonType::Number]));
        assert_eq!(
            (threshold.minimum, threshold.maximum),
            (Some(20.0), Some(90.0))
        );
    }

    /// A module whose stored declaration Subconscious can't read comes as a
    /// row with only its id, status and reason; it reads beside the healthy
    /// rows, in the list and in a watch's first state, and hides none of
    /// them.
    #[test]
    fn a_declaration_it_cant_read_is_one_row_beside_the_healthy_ones() {
        let listed =
            decode_modules(&bytes(&sample("modules.declaration-error.reply.json"))).unwrap();
        let Some(WatchEvent::Resync(watched)) =
            decode_watch(&bytes(&sample("watch.declaration-error.resync.json"))).unwrap()
        else {
            panic!("a resync");
        };
        for modules in [listed, watched] {
            let [daemon, bad, reader] = modules.modules.as_slice() else {
                panic!("expected the refused declaration beside two healthy rows");
            };
            assert_eq!(daemon.module_id, "daemon");
            assert_eq!(daemon.status, Status::Adopted);
            assert_eq!(bad.module_id, "sample-extra");
            assert_eq!(bad.status, Status::Other("value_invalid".into()));
            assert!(
                bad.status_reason
                    .as_deref()
                    .is_some_and(|reason| reason.contains("not lossless"))
            );
            assert_eq!(bad.display_name, None);
            assert_eq!(bad.schema_digest, None);
            assert_eq!(reader.module_id, "sample-reader");
            assert_eq!(reader.status, Status::Adopted);
        }
    }

    /// An empty table is a value like any other, and `config.show` says
    /// where it came from. Without that the page can't tell the person's
    /// own empty table from the default one, so it can't offer to take
    /// theirs away.
    #[test]
    fn an_empty_table_has_a_source() {
        for (name, source) in [
            ("show-empty-objects.reply.json", "user"),
            ("show-empty-objects-default.reply.json", "default"),
        ] {
            let show = decode_show(&bytes(&sample(name))).unwrap();
            assert_eq!(show.value_at("/projects"), Some(&json!({})), "{name}");
            assert_eq!(show.source_of("/projects"), Some(source), "{name}");
        }
    }

    /// The flexible schema sample's three shapes: an opaque value that is
    /// `true` or an object, a value that is a count or a word, and an
    /// optional number with no default, which stays unset until set.
    /// The daemon's sample marks the whole module live and one field as read
    /// by new sessions only; that field keeps its own class.
    #[test]
    fn a_field_keeps_its_own_apply_class() {
        let schema = decode_schema(&bytes(&sample("schema-new-sessions.reply.json"))).unwrap();
        let model = schema
            .fields
            .iter()
            .find(|field| field.pointer == "/default_model")
            .expect("the sample's one field");
        assert_eq!(model.apply.as_deref(), Some("new_sessions"));
    }

    #[test]
    fn the_flexible_schema_reads_as_one_field_per_value() {
        let schema = decode_schema(&bytes(&sample("schema-flexible.reply.json"))).unwrap();
        let by = |pointer: &str| {
            schema
                .fields
                .iter()
                .find(|field| field.pointer == pointer)
                .unwrap_or_else(|| panic!("no {pointer}"))
        };
        let server = by("/language_server");
        assert_eq!(server.kind, FieldKind::Json);
        assert_eq!(
            server.declared_types,
            Some(vec![JsonType::Boolean, JsonType::Object])
        );
        assert!(server.children.is_empty());
        assert_eq!(server.default, Some(json!(true)));
        let runs = by("/max_runs");
        assert_eq!(
            runs.kind,
            FieldKind::Scalars(vec!["integer".into(), "string".into()])
        );
        assert_eq!(runs.default, Some(json!(4)));
        let projects = by("/projects");
        assert_eq!(projects.pattern_properties.len(), 1);
        let enabled = &projects.pattern_properties["^[a-z-]+$"];
        assert_eq!(enabled.kind, FieldKind::Boolean);
        assert_eq!(enabled.default, Some(json!(false)));
        assert_eq!(enabled.layers, ["user"]);
        let rating = by("/rating_override");
        assert_eq!(rating.kind, FieldKind::Number);
        assert!(!rating.required);
        assert_eq!(rating.default, None);
    }

    /// A field marked `"x-ck-kind": "json"` is one opaque value, even when
    /// its schema has one object branch that would otherwise open into
    /// children; a list of scalar types is one value of any of them.
    #[test]
    fn an_opaque_value_and_a_scalar_type_list_are_one_field_each() {
        let opaque = field(
            &json!({
                "title":"Hooks", "x-ck-kind":"json",
                "oneOf":[{"type":"boolean"}, {"type":"object", "properties":{"enabled":{"type":"boolean"}}}]
            }),
            "/hooks".into(),
        )
        .unwrap();
        assert_eq!(opaque.kind, FieldKind::Json);
        assert!(opaque.children.is_empty());
        assert_eq!(opaque.title.as_deref(), Some("Hooks"));
        let free = field(&json!({"x-ck-kind":"json"}), "/free".into()).unwrap();
        assert_eq!(free.kind, FieldKind::Json);
        let either = field(&json!({"type":["string", "number"]}), "/size".into()).unwrap();
        assert_eq!(
            either.kind,
            FieldKind::Scalars(vec!["string".into(), "number".into()])
        );
        let mixed = field(&json!({"type":["string", "object"]}), "/mixed".into()).unwrap();
        assert_eq!(
            mixed.kind,
            FieldKind::Unknown("[\"string\",\"object\"]".into())
        );
    }

    /// A number marked as a time, a size or a percentage keeps the unit its
    /// value is in. A unit this app doesn't know, or a mark on a value that
    /// isn't one number, gives none, so the setting shows its plain number.
    #[test]
    fn settings_display_marks_name_the_unit_of_a_number() {
        let unit = |schema: Value| field(&schema, "/x".into()).unwrap().unit;
        for (name, expected) in [
            ("ms", Unit::Milliseconds),
            ("s", Unit::Seconds),
            ("min", Unit::Minutes),
            ("h", Unit::Hours),
            ("d", Unit::Days),
        ] {
            assert_eq!(
                unit(json!({"type":"integer", "x-ck-kind":"duration", "x-ck-unit": name})),
                Some(expected)
            );
        }
        for (name, expected) in [
            ("bytes", Unit::Bytes),
            ("KiB", Unit::Kibibytes),
            ("MiB", Unit::Mebibytes),
            ("GiB", Unit::Gibibytes),
        ] {
            assert_eq!(
                unit(json!({"type":"number", "x-ck-kind":"bytes", "x-ck-unit": name})),
                Some(expected)
            );
        }
        assert_eq!(
            unit(json!({"type":"integer", "x-ck-kind":"bytes"})),
            Some(Unit::Bytes),
            "a size with no unit is in bytes"
        );
        assert_eq!(
            unit(json!({"type":"number", "x-ck-kind":"percent", "minimum": 0, "maximum": 100})),
            Some(Unit::Percent)
        );

        // Units this app doesn't know, and a duration that names none.
        for schema in [
            json!({"type":"integer", "x-ck-kind":"duration"}),
            json!({"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"weeks"}),
            json!({"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"MS"}),
            json!({"type":"integer", "x-ck-kind":"duration", "x-ck-unit": 1000}),
            json!({"type":"integer", "x-ck-kind":"bytes", "x-ck-unit":"KB"}),
            json!({"type":"integer", "x-ck-kind":"bytes", "x-ck-unit":"TiB"}),
            json!({"type":"integer", "x-ck-kind":"bytes", "x-ck-unit":"ms"}),
            json!({"type":"integer", "x-ck-kind":"duration", "x-ck-unit":"MiB"}),
            json!({"type":"integer", "x-ck-kind":"future_size", "x-ck-unit":"ms"}),
            json!({"type":"integer", "x-ck-unit":"ms"}),
        ] {
            assert_eq!(unit(schema.clone()), None, "{schema}");
        }
        // Marks on a value that isn't one number. A duration kept as text
        // ("5s") keeps its own form.
        for schema in [
            json!({"type":"string", "x-ck-kind":"duration", "x-ck-unit":"s"}),
            json!({"type":"string", "x-ck-kind":"duration", "pattern":"^[0-9]+[smh]$"}),
            json!({"type":["integer", "null"], "x-ck-kind":"duration", "x-ck-unit":"ms"}),
            json!({"type":"array", "items":{"type":"integer"}, "x-ck-kind":"bytes"}),
            json!({"type":"object", "x-ck-kind":"percent"}),
            json!({"type":"boolean", "x-ck-kind":"percent"}),
        ] {
            assert_eq!(unit(schema.clone()), None, "{schema}");
        }
        let text = field(
            &json!({"type":"string", "x-ck-kind":"duration", "x-ck-unit":"s"}),
            "/x".into(),
        )
        .unwrap();
        assert_eq!(text.kind, FieldKind::String);
        assert_eq!(text.ck_kind.as_deref(), Some("duration"));
    }

    /// A value shows with its numbers written as the gate's digest covers
    /// them, as the phone's approval cards print them, and the largest whole
    /// number a card can carry exactly.
    #[test]
    fn a_value_shows_its_numbers_as_the_digest_covers_them() {
        for (number, text) in [
            (json!(1e3), "1000"),
            (json!(1.10), "1.1"),
            (json!(0.000001), "0.000001"),
            (json!(1e-7), "1e-7"),
            (json!(123456789012.5), "123456789012.5"),
            (json!(9007199254740991u64), "9007199254740991"),
            (json!(-0.5), "-0.5"),
            (json!(1e21), "1e+21"),
            (json!(1.5e300), "1.5e+300"),
            (json!(-0.0), "0"),
        ] {
            assert_eq!(displayed(&number), text, "{number}");
        }
        assert_eq!(displayed(&json!("1e3")), "1e3", "text stays as written");
        assert_eq!(
            displayed(&json!({"limit": 0.000001, "on": true, "list": [1e3, "a"]})),
            r#"{"limit":0.000001,"on":true,"list":[1000,"a"]}"#
        );
    }

    #[test]
    fn one_of_selects_only_an_unambiguous_object_branch() {
        let selected = field(&json!({
            "title":"Outer", "description":"Outer help", "x-ck-layers":["user"],
            "oneOf":[{"type":"boolean"}, {"type":"object", "properties":{"enabled":{"type":"boolean"}}}]
        }), "/group".into()).unwrap();
        assert_eq!(selected.kind, FieldKind::Object);
        assert_eq!(selected.title.as_deref(), Some("Outer"));
        assert_eq!(selected.description.as_deref(), Some("Outer help"));
        assert_eq!(selected.layers, ["user"]);
        assert_eq!(selected.children[0].pointer, "/group/enabled");
        for branches in [
            json!([{"type":"boolean"}, {"type":"string"}]),
            json!([{"type":"object"}, {"type":"object"}]),
        ] {
            let unknown = field(&json!({"oneOf":branches}), "/ambiguous".into()).unwrap();
            assert_eq!(unknown.kind, FieldKind::Unknown("oneOf".into()));
            assert!(unknown.children.is_empty());
        }
    }

    #[test]
    fn show_helpers_preserve_absence_null_and_open_layers() {
        let mut value = sample("show.reply.json");
        value["effective"]["null_value"] = Value::Null;
        value["layers"][1]["document"]["limit"] = json!(999);
        value["sources"]["/limit"] = json!("future_layer");
        value["through"] = json!("future_layer");
        value["project_id"] = json!("project");
        value["pending_plan"] = json!("pending");
        let show = decode_show(&bytes(&value)).unwrap();
        assert_eq!(show.value_at("/limit"), Some(&json!(4)));
        assert_eq!(show.value_at("/null_value"), Some(&Value::Null));
        assert_eq!(show.value_at("/absent"), None);
        assert_eq!(show.source_of("/limit"), Some("future_layer"));
        assert_eq!(show.source_of("/absent"), None);
        assert_eq!(show.default_of("/limit"), Some(&json!(2)));
        assert_eq!(show.default_of("/credential"), None);
        assert_eq!(show.through.as_deref(), Some("future_layer"));
        assert_eq!(show.project_id.as_deref(), Some("project"));
        assert_eq!(show.pending_plan.as_deref(), Some("pending"));
    }

    #[test]
    fn changed_value_kinds_and_apply_values_remain_open() {
        let mut reply = sample("plan-edit.json")["reply"].clone();
        let field = &mut reply["view"]["plan"]["changeset"]["fields"][0];
        field["old"] = json!({"kind":"absent"});
        field["new"] = json!({"kind":"future_kind", "value":9});
        field["apply"] = json!("future_apply");
        let plan = decode_plan(&bytes(&reply)).unwrap();
        assert_eq!(plan.fields[0].old, None);
        assert_eq!(plan.fields[0].new, None);
        assert_eq!(plan.fields[0].apply, "future_apply");
        assert_eq!(
            plan.raw["plan"]["changeset"]["fields"][0]["new"]["kind"],
            "future_kind"
        );
        reply["view"]["plan"]["changeset"]["fields"][0]["new"] =
            json!({"kind":"value", "value":null});
        assert_eq!(
            decode_plan(&bytes(&reply)).unwrap().fields[0].new,
            Some(Value::Null)
        );
    }

    #[test]
    fn required_members_fail_loudly_and_channel_zero_bodies_are_bare() {
        let mut modules = sample("modules.reply.json");
        modules.as_object_mut().unwrap().remove("stamped");
        assert!(decode_modules(&bytes(&modules)).is_err());
        let mut show = sample("show.reply.json");
        show.as_object_mut().unwrap().remove("base_generation");
        assert!(decode_show(&bytes(&show)).is_err());
        let mut schema = sample("schema.reply.json");
        schema.as_object_mut().unwrap().remove("schema_digest");
        assert!(decode_schema(&bytes(&schema)).is_err());
        let mut plan = sample("plan-edit.json")["reply"].clone();
        plan["view"].as_object_mut().unwrap().remove("digest");
        assert!(decode_plan(&bytes(&plan)).is_err());
        assert!(decode_modules(&bytes(&json!({"result": sample("modules.reply.json")}))).is_err());
        assert!(decode_show(&bytes(&json!({"result": sample("show.reply.json")}))).is_err());
    }

    fn sample_025_40(name: &str) -> Value {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/core-0.25.40-pretag/config-settings-v1");
        serde_json::from_slice(&fs::read(dir.join(name)).unwrap()).unwrap()
    }

    #[test]
    fn the_025_40_samples_read_waiting_parts_and_nothing_to_approve() {
        let sentence = "Chat Views is off, so its changed settings wait until it runs again.";
        let waiting: PlanView =
            decode_plan(&bytes(&sample_025_40("plan-waiting-module.json")["reply"])).unwrap();
        assert_eq!(
            &waiting.waiting_modules[..],
            [WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: sentence.into(),
            }]
        );
        assert!(!waiting.nothing_to_approve);
        assert!(waiting.can_apply());
        assert_eq!(waiting.fields.len(), 1);
        assert_eq!(waiting.fields[0].module_id, "demo");
        assert_eq!(waiting.fields[0].path, "/limit");
        assert_eq!(
            waiting.raw["waiting_modules"][0]["message"],
            json!(sentence)
        );

        let none: PlanView = decode_plan(&bytes(
            &sample_025_40("plan-nothing-to-approve.json")["reply"],
        ))
        .unwrap();
        assert!(none.nothing_to_approve);
        assert!(none.fields.is_empty());
        assert_eq!(none.waiting_modules, waiting.waiting_modules);

        for (file, expected) in [
            ("plan-waiting-module.json", &waiting),
            ("plan-nothing-to-approve.json", &none),
        ] {
            let view = sample(file)["reply"]["view"].take();
            let typed = plan_of(serde_json::from_value(view).unwrap()).unwrap();
            assert_eq!(typed.waiting_modules, expected.waiting_modules, "{file}");
            assert_eq!(
                typed.nothing_to_approve, expected.nothing_to_approve,
                "{file}"
            );
        }

        // An older service sends neither member.
        let older = decode_plan(&bytes(&sample("plan-edit.json")["reply"])).unwrap();
        assert!(older.waiting_modules.is_empty());
        assert!(!older.nothing_to_approve);
    }

    #[test]
    fn no_state_of_a_waiting_module_makes_the_plan_or_row_unreadable() {
        let sentence = "Chat Views is off, so its changed settings wait until it runs again.";
        for state in [
            json!("off"),
            json!("stopped"),
            json!("failed"),
            json!("starting"),
            json!("not_running"),
            json!("restarting_after_crash"),
            Value::Null,
            json!(7),
        ] {
            let mut reply = sample_025_40("plan-waiting-module.json")["reply"].clone();
            reply["view"]["waiting_modules"][0]["state"] = state.clone();
            let plan = decode_plan(&bytes(&reply)).unwrap();
            assert_eq!(plan.waiting_modules.len(), 1);
            assert_eq!(plan.waiting_modules[0].message, sentence);
            assert_eq!(plan.waiting_modules[0].module_id, "occipital");
            if state == json!("restarting_after_crash") {
                assert_eq!(plan.waiting_modules[0].state, "restarting_after_crash");
            }
        }
        let mut missing = sample_025_40("plan-waiting-module.json")["reply"].clone();
        missing["view"]["waiting_modules"][0]
            .as_object_mut()
            .unwrap()
            .remove("state");
        let plan = decode_plan(&bytes(&missing)).unwrap();
        assert_eq!(plan.waiting_modules[0].state, "");
        assert_eq!(plan.waiting_modules[0].message, sentence);
    }

    #[test]
    fn refusal_wording_matches_operation_errors() {
        for (code, sentence) in [
            (
                "config_changed_since_review",
                "These settings changed since you opened them. Review the change again.",
            ),
            (
                "unknown_plan",
                "This change is no longer waiting: it was applied, discarded or replaced.",
            ),
            (
                "plan_in_review",
                "This change is being approved right now, so it can't be discarded.",
            ),
            ("unknown_module", "CortexKit doesn't know this module."),
            ("module_ungated", "This module isn't managed here yet."),
            (
                "layer_not_served",
                "Workspace and project settings can't be changed here yet.",
            ),
        ] {
            assert_eq!(refusal_sentence(code), Some(sentence));
        }
        assert_eq!(refusal_sentence("future_error"), None);
    }
}
