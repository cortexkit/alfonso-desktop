//! A part of an Alfonso's context shown as the model saw it: the window that
//! opens from a row of the context breakdown.
//!
//! Each row comes from the module that wrote that part. The runner that built
//! the request serves the system prompt and the tool definitions. Magic Context
//! serves what it puts in the conversation's first two messages: memories,
//! compartments (the summaries of earlier history), the user profile and
//! project docs. This module holds what the window draws, in one shape for all
//! six rows, and the rules that turn a tool's input schema into a table of
//! parameters. The reads that fill it live with each module's wire code.

use crate::clock::Zone;
use serde_json::Value;

use crate::model::{ago_phrase, number, tokens};

/// Moves the pick through context entries, or to the first or last entry.
pub const ENTRY_HINT: &str = "Pick entry";
/// Reads the context again after a failed read.
pub const RETRY_HINT: &str = "Try again";

/// The breakdown rows that open a window, by the part name Magic Context's
/// token breakdown gives each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Row {
    SystemPrompt,
    ToolDefinitions,
    Memories,
    Compartments,
    UserProfile,
    ProjectDocs,
}

impl Row {
    /// The row for a breakdown part, or `None` for a part with no window,
    /// such as the conversation or notices.
    pub fn of_part(part: &str) -> Option<Self> {
        Some(match part {
            "system_prompt" => Self::SystemPrompt,
            "tool_definitions" => Self::ToolDefinitions,
            "memory" => Self::Memories,
            "history_summaries" => Self::Compartments,
            "user_profile" => Self::UserProfile,
            "project_docs" => Self::ProjectDocs,
            _ => return None,
        })
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::SystemPrompt => "System prompt",
            Self::ToolDefinitions => "Tool definitions",
            Self::Memories => "Memories",
            Self::Compartments => "Compartments",
            Self::UserProfile => "User profile",
            Self::ProjectDocs => "Project docs",
        }
    }

    /// Which module wrote this part, so the window can say where it is from.
    pub fn from_runner(self) -> bool {
        matches!(self, Self::SystemPrompt | Self::ToolDefinitions)
    }
}

/// A token count, and whether it was measured or estimated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub count: u64,
    pub exact: bool,
}

/// What the window draws for one row.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub row: Row,
    /// The whole part's size, when its module gives one.
    pub tokens: Option<Tokens>,
    /// How many pieces it holds (docs, memories, summaries), when known.
    pub count: Option<usize>,
    /// When the request it is from was made, in milliseconds since the epoch.
    pub at_ms: Option<i64>,
    /// The part is ready for the next request, which the model hasn't seen
    /// yet, rather than taken from the last one.
    pub pending: bool,
    /// Plain sentences the window shows above the part: that a newer version
    /// waits, that a login may add text in front, and the like.
    pub notes: Vec<String>,
    pub body: Body,
}

/// A token count in compact words, with a marker when it is estimated.
pub fn size(tokens_: Option<Tokens>) -> Option<String> {
    tokens_.map(|t| {
        let n = tokens(t.count as f64);
        if t.exact { n } else { format!("~{n}") }
    })
}

/// How much the part holds, when its request was made and which module wrote it.
pub fn summary(row: Row, part: &Part, now: i64, zone: Zone) -> String {
    let mut bits = Vec::new();
    let total = size(part.tokens).map(|s| format!("{s} tokens"));
    let count = part.count.map(|n| {
        let noun = match row {
            Row::ToolDefinitions => ("tool", "tools"),
            Row::Memories => ("memory", "memories"),
            Row::ProjectDocs => ("doc", "docs"),
            Row::Compartments => ("summary", "summaries"),
            _ => ("piece", "pieces"),
        };
        format!(
            "{} {}",
            number(n as f64),
            if n == 1 { noun.0 } else { noun.1 }
        )
    });
    match (count, total) {
        (Some(count), Some(total)) => bits.push(format!("{count} \u{b7} {total}")),
        (count, total) => bits.extend(count.or(total)),
    }
    bits.push(match part.at_ms {
        _ if part.pending => "For the next request".into(),
        Some(at) => format!(
            "From the request at {} ({})",
            crate::model::written_at(at, now, zone),
            ago_phrase(now, at)
        ),
        // A runner may hold the text without the time it took effect.
        None => "Age not known".into(),
    });
    bits.push(
        if row.from_runner() {
            "From the runner\u{2019}s plan"
        } else {
            "Added by Magic Context"
        }
        .to_string(),
    );
    bits.join("   ")
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    /// Blocks shown one under another, such as the user profile, or the
    /// memories followed by what changed since they were written.
    Column(Vec<Block>),
    /// Several pieces, each shown on its own beside a list of them: tools,
    /// project docs.
    Entries(Vec<Entry>),
}

impl Body {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Column(blocks) => blocks.is_empty(),
            Self::Entries(entries) => entries.is_empty(),
        }
    }
}

/// One block of a [`Body::Column`].
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    /// Markdown, under a caption when it isn't the part's main text.
    Text {
        caption: Option<String>,
        text: String,
    },
    /// Memories one per row, with their category, under a caption naming
    /// whose they are when the row holds more than one block.
    Memories {
        caption: Option<String>,
        rows: Vec<Memory>,
    },
    /// An image the model was sent, such as the memories that did not fit
    /// as text, with the words sent beside it.
    Image {
        caption: String,
        mime: String,
        bytes: std::sync::Arc<[u8]>,
    },
}

/// One memory as the model read it.
#[derive(Clone, Debug, PartialEq)]
pub struct Memory {
    pub category: Option<String>,
    /// The project it is shared from, when it isn't the Alfonso's own.
    pub source: Option<String>,
    pub text: String,
    pub tokens: Option<Tokens>,
}

/// One piece of a part, listed by name with its size.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub tokens: Option<Tokens>,
    pub body: EntryBody,
}

#[derive(Clone, Debug, PartialEq)]
pub enum EntryBody {
    /// Markdown, such as a project doc.
    Text(String),
    Tool(Tool),
}

/// A tool as offered to the model.
#[derive(Clone, Debug, PartialEq)]
pub struct Tool {
    pub description: String,
    pub params: Vec<Param>,
    /// The input schema as sent, pretty-printed, for when the table leaves
    /// something out.
    pub schema: String,
    /// The module that provides it, when the runner names it.
    pub provider: Option<String>,
}

/// One parameter of a tool, from its input schema.
#[derive(Clone, Debug, PartialEq)]
pub struct Param {
    /// The name, with the names of the objects it sits in before it, such as
    /// `options.depth`.
    pub name: String,
    /// The type in words, such as `string`, `integer · 1 to 10` or
    /// `one of: fast, slow`.
    pub kind: String,
    pub required: bool,
    pub description: String,
}

impl Tool {
    pub fn new(description: String, schema: &Value) -> Self {
        Self {
            description,
            params: params(schema),
            schema: serde_json::to_string_pretty(schema).unwrap_or_default(),
            provider: None,
        }
    }

    /// The tool as provided by `provider`, when that is known.
    pub fn from(mut self, provider: Option<String>) -> Self {
        self.provider = provider;
        self
    }
}

/// The parameters of an input schema, in the order the schema lists them.
/// An object parameter's own properties follow it, named under it, so a
/// nested option is still a row of its own. Anything the table can't say
/// stays in the schema shown under it.
pub fn params(schema: &Value) -> Vec<Param> {
    let mut rows = Vec::new();
    collect(schema, "", &mut rows);
    rows
}

fn collect(schema: &Value, prefix: &str, rows: &mut Vec<Param>) {
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return;
    };
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    for (name, property) in properties {
        let full = format!("{prefix}{name}");
        rows.push(Param {
            name: full.clone(),
            kind: kind(property),
            required: required.contains(&name.as_str()),
            description: property
                .get("description")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        });
        collect(property, &format!("{full}."), rows);
    }
}

/// A property's type in words.
fn kind(property: &Value) -> String {
    if let Some(values) = property.get("enum").and_then(Value::as_array) {
        let listed: Vec<String> = values.iter().map(literal).collect();
        return format!("one of: {}", listed.join(", "));
    }
    if let Some(value) = property.get("const") {
        return format!("always {}", literal(value));
    }
    let mut base = match property.get("type") {
        Some(Value::String(name)) => name.clone(),
        Some(Value::Array(names)) => names
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(" or "),
        _ => ["anyOf", "oneOf"]
            .iter()
            .find_map(|key| property.get(*key).and_then(Value::as_array))
            .map(|choices| {
                choices
                    .iter()
                    .map(kind)
                    .filter(|k| !k.is_empty())
                    .collect::<Vec<_>>()
                    .join(" or ")
            })
            .unwrap_or_default(),
    };
    if base == "array"
        && let Some(items) = property.get("items")
    {
        let of = kind(items);
        if !of.is_empty() {
            base = format!("array of {of}");
        }
    }
    let number = |key: &str| schema_bound(property.get(key).and_then(Value::as_f64));
    match (number("minimum"), number("maximum")) {
        (Some(low), Some(high)) => format!("{base} · {} to {}", plain(low), plain(high)),
        (Some(low), None) => format!("{base} · at least {}", plain(low)),
        (None, Some(high)) => format!("{base} · at most {}", plain(high)),
        (None, None) => base,
    }
}

/// A schema's `minimum` or `maximum` as a limit a person should read, or
/// none. Schema writers mark "no limit" on an integer with the largest
/// integer a JavaScript number holds exactly (2^53 − 1, or its negative),
/// so a bound that far out is no bound: "at least 1", not "1 to
/// 9007199254740991".
pub fn schema_bound(value: Option<f64>) -> Option<f64> {
    const NO_LIMIT: f64 = 9_007_199_254_740_991.;
    value.filter(|bound| bound.abs() < NO_LIMIT)
}

fn literal(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn plain(number: f64) -> String {
    if number.fract() == 0. && number.abs() < 1e16 {
        format!("{}", number as i64)
    } else {
        number.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A request from another day says its day, not a bare time that
    /// reads as today's.
    #[test]
    fn a_part_from_another_days_request_names_that_day() {
        let utc = |y, m, d| {
            chrono::NaiveDate::from_ymd_opt(y, m, d)
                .unwrap()
                .and_hms_opt(17, 26, 0)
                .unwrap()
                .and_utc()
                .timestamp_millis()
        };
        let now = utc(2026, 12, 4) + 3_600_000;
        let said = |at| {
            let part = Part {
                row: Row::Memories,
                tokens: None,
                count: None,
                at_ms: Some(at),
                pending: false,
                notes: Vec::new(),
                body: Body::Column(Vec::new()),
            };
            summary(Row::Memories, &part, now, Zone::Utc)
        };
        assert!(said(utc(2026, 12, 4)).starts_with("From the request at 17:26 (1h ago)"));
        assert!(said(utc(2026, 11, 12)).starts_with("From the request at 12 Nov 17:26 ("));
        assert!(said(utc(2025, 11, 12)).starts_with("From the request at 12 Nov 2025 17:26 ("));
    }

    #[test]
    fn each_window_row_is_named_by_its_breakdown_part() {
        assert_eq!(Row::of_part("tool_definitions"), Some(Row::ToolDefinitions));
        assert_eq!(Row::of_part("history_summaries"), Some(Row::Compartments));
        assert_eq!(Row::of_part("memory").map(Row::title), Some("Memories"));
        assert_eq!(Row::of_part("conversation"), None);
        assert!(Row::SystemPrompt.from_runner() && !Row::ProjectDocs.from_runner());
    }

    #[test]
    fn a_schema_becomes_rows_in_its_own_order_with_nested_options_named_under_them() {
        let schema = json!({
            "type": "object",
            "properties": {
                "command": {"type": "string", "description": "What to run."},
                "timeout": {"type": "integer", "minimum": 1, "maximum": 9007199254740991_i64},
                "mode": {"enum": ["fast", "slow"], "description": "How."},
                "paths": {"type": "array", "items": {"type": "string"}},
                "limits": {
                    "type": "object",
                    "properties": {"depth": {"type": ["integer", "null"], "minimum": 0}},
                    "required": ["depth"]
                },
                "target": {"anyOf": [{"type": "string"}, {"type": "array", "items": {"type": "string"}}]},
                "kind": {"const": "plain"}
            },
            "required": ["command"]
        });
        let rows = params(&schema);
        let shown: Vec<(&str, &str, bool)> = rows
            .iter()
            .map(|p| (p.name.as_str(), p.kind.as_str(), p.required))
            .collect();
        assert_eq!(
            shown,
            [
                ("command", "string", true),
                ("timeout", "integer · at least 1", false),
                ("mode", "one of: fast, slow", false),
                ("paths", "array of string", false),
                ("limits", "object", false),
                ("limits.depth", "integer or null · at least 0", true),
                ("target", "string or array of string", false),
                ("kind", "always plain", false),
            ]
        );
        assert_eq!(rows[0].description, "What to run.");
        assert_eq!(rows[2].description, "How.");
    }

    #[test]
    fn a_tool_keeps_its_schema_as_sent_beside_the_table() {
        let schema = json!({"type": "object", "properties": {"q": {"type": "string"}}});
        let tool = Tool::new("Finds things.".into(), &schema);
        assert_eq!(tool.params.len(), 1);
        assert!(tool.schema.contains("\"q\""));
        // A schema without properties has no rows, and still shows whole.
        assert!(
            Tool::new(String::new(), &json!({"type": "object"}))
                .params
                .is_empty()
        );
    }
}
