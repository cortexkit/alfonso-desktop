//! What one setting's row says: the module's words, the value in a few
//! words, the line under the words, and the groups a module's page is cut
//! into. Every row follows the same rule, whatever kind of value it holds.

use std::collections::BTreeSet;
use std::sync::Mutex;

use serde_json::Value;

use crate::panes::settings::state::SettingsState;
use crate::wire::projects::Workspace;
use crate::wire::settings::{DraftKey, EditAction, Field, Level, Schema, Show, ShowPair};

use super::editing::{Draft, allowed_field, permitted, personal, split, validate};
use super::forms::{self, Form, Position};
use super::{NOT_SET, Section, text_of};
use super::{levels, project_rows, words};

mod placement;
pub mod source;

pub use placement::{
    outside_project, project_only, single_control, single_control_help, trimmed_rows,
};

/// Words that end with a full stop without ending a sentence. Each is
/// written without its last full stop and compared without regard to case.
const ABBREVIATIONS: [&str; 12] = [
    "e.g", "i.e", "etc", "vs", "cf", "approx", "incl", "esp", "no", "mr", "mrs", "dr",
];

/// A module's description cut after its first sentence, and the rest, if
/// there is any. A sentence ends at `.`, `!` or `?` (with any closing quote
/// or bracket after it) followed by a space, when the next word does not
/// start with a small letter and the word before is not an abbreviation
/// such as "e.g." or "i.e.". Nothing the module wrote is dropped: the two
/// parts hold every word, with the spaces between them trimmed.
pub fn first_sentence(text: &str) -> (&str, Option<&str>) {
    let text = text.trim();
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        if !matches!(c, '.' | '!' | '?') {
            continue;
        }
        let mut end = at + c.len_utf8();
        while let Some(&(next, close)) = chars.peek() {
            if matches!(close, '"' | '\'' | ')' | ']' | '\u{201d}' | '\u{2019}') {
                end = next + close.len_utf8();
                chars.next();
            } else {
                break;
            }
        }
        let rest = &text[end..];
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let rest = rest.trim_start();
        if rest.is_empty() {
            break;
        }
        if rest.starts_with(char::is_lowercase) {
            continue;
        }
        if c == '.' && abbreviated(&text[..at]) {
            continue;
        }
        return (&text[..end], Some(rest));
    }
    (text, None)
}

/// Whether the word just before a full stop is an abbreviation: one of
/// [`ABBREVIATIONS`], or a word with a full stop inside it ("U.S").
fn abbreviated(before: &str) -> bool {
    let word = before
        .rsplit(|c: char| c.is_whitespace() || c == '(' || c == '[')
        .next()
        .unwrap_or_default();
    word.contains('.')
        || ABBREVIATIONS
            .iter()
            .any(|short| word.eq_ignore_ascii_case(short))
}

/// An option as the person reads it. The settings format gives no option
/// names, so a word the module uses as an id shows with a capital and its
/// hyphens and underscores as spaces ("openai_compatible" reads "Openai
/// compatible"); a number or a switch's value shows as written.
pub fn choice_name(value: &Value) -> String {
    match value {
        Value::String(id) => {
            let spaced = id.replace(['-', '_'], " ");
            let mut letters = spaced.chars();
            match letters.next() {
                Some(first) => first.to_uppercase().chain(letters).collect(),
                None => spaced,
            }
        }
        other => text_of(other),
    }
}

/// An option as the person reads it: the title the module gives the value
/// (a `oneOf` branch's title), else the value written as words by
/// [`choice_name`].
pub fn choice_label(field: &Field, value: &Value) -> String {
    field
        .choices
        .iter()
        .position(|choice| choice == value)
        .and_then(|at| field.choice_titles.get(at).cloned().flatten())
        .unwrap_or_else(|| choice_name(value))
}

/// A number as the app's other numbers read, with its whole part's digits
/// grouped in threes ("500,000", "1,234.5"). Only the words change: the
/// value stored and sent keeps no separators.
pub fn number_text(value: &Value) -> String {
    let text = text_of(value);
    if !value.is_number() || text.contains(['e', 'E']) {
        return text;
    }
    let (sign, unsigned) = match text.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", text.as_str()),
    };
    let (whole, fraction) = match unsigned.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (unsigned, None),
    };
    let mut grouped = String::new();
    for (at, digit) in whole.chars().enumerate() {
        if at > 0 && (whole.len() - at) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    match fraction {
        Some(fraction) => format!("{sign}{grouped}.{fraction}"),
        None => format!("{sign}{grouped}"),
    }
}

/// A scalar's value as its field shows it: a number grouped as
/// [`number_text`], or in its unit where the module keeps it in one
/// ([`super::units`]), anything else as [`text_of`].
pub fn field_text(field: &Field, value: &Value) -> String {
    match field.kind {
        crate::wire::settings::FieldKind::Integer | crate::wire::settings::FieldKind::Number => {
            super::units::text(field, value).unwrap_or_else(|| number_text(value))
        }
        _ => text_of(value),
    }
}

/// How many characters a list's items may take, joined, before the list
/// reads as a count instead.
const SUMMARY_CHARACTERS: usize = 24;

fn value_count(n: usize) -> String {
    if n == 1 {
        "1 value".into()
    } else {
        format!("{n} values")
    }
}

/// A list or a table in a few words: "None" when it is empty, its items
/// when they are short words that fit, and otherwise how many values it
/// holds. A value no one sets reads "Not set".
pub fn summary(value: Option<&Value>) -> String {
    match value {
        None => NOT_SET.into(),
        Some(Value::Array(items)) if items.is_empty() => "None".into(),
        Some(Value::Object(members)) if members.is_empty() => "None".into(),
        Some(Value::Array(items)) => {
            let words: Option<Vec<String>> = items
                .iter()
                .map(|item| match item {
                    Value::String(_) | Value::Number(_) | Value::Bool(_) => Some(text_of(item)),
                    _ => None,
                })
                .collect();
            match words.map(|words| words.join(", ")) {
                Some(joined) if joined.chars().count() <= SUMMARY_CHARACTERS => joined,
                _ => value_count(items.len()),
            }
        }
        Some(Value::Object(members)) => {
            // An object reads as its members, the way the person would
            // write them ("kind: tokens, tokens: 4,000"), so a union of
            // objects shows what it holds instead of a count of members.
            let joined = readable(&Value::Object(members.clone()));
            if joined.chars().count() <= READABLE_CHARACTERS {
                joined
            } else {
                value_count(members.len())
            }
        }
        Some(other) => {
            let text = text_of(other);
            if text.chars().count() <= SUMMARY_CHARACTERS {
                text
            } else {
                value_count(1)
            }
        }
    }
}

/// How many characters an object's members may take, written out, before
/// it reads as a count instead.
const READABLE_CHARACTERS: usize = 80;

/// A value written for reading, not as JSON: text as it is, numbers with
/// their digits grouped, an object as its members ("name: value") and a
/// list as its items, each separated by commas.
pub fn readable(value: &Value) -> String {
    match value {
        Value::Object(members) => members
            .iter()
            .map(|(name, value)| match value {
                Value::Object(_) | Value::Array(_) => format!("{name}: ({})", readable(value)),
                _ => format!("{name}: {}", readable(value)),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Array(items) => items
            .iter()
            .map(|item| match item {
                Value::Object(_) | Value::Array(_) => format!("({})", readable(item)),
                _ => readable(item),
            })
            .collect::<Vec<_>>()
            .join(", "),
        Value::Number(_) => number_text(value),
        Value::String(text) if text.is_empty() => words::EMPTY_TEXT.into(),
        other => text_of(other),
    }
}

/// Whether a setting's values open a page of their own instead of showing
/// on its row: a list, a value per key, or a list of entries this app
/// can't change yet.
pub fn opens_page(field: &Field) -> bool {
    match forms::form(field, Position::Row) {
        Form::Map(_) | Form::List(_) => true,
        Form::ReadOnly(_) => field.kind == crate::wire::settings::FieldKind::Array,
        _ => false,
    }
}

/// The setting whose own page shows the value at `path`: the deepest one
/// along the path whose values open a page, walked by the path's escaped
/// segments. A list inside a map's entry has a page of its own, so an
/// item of it shows there, not on the page of the map around it. A map's
/// entry or a list's item is never such a setting: the schema declares it
/// with an empty pointer, and the page around it draws it. Nor is a map
/// keyed by project ids (see [`personal`]): it has no page, and a
/// project's members of it are rows of its module's page. None when the
/// value shows on its module's page.
pub fn owner_page<'p>(schema: &Schema, path: &'p str) -> Option<&'p str> {
    path.match_indices('/')
        .skip(1)
        .map(|(at, _)| &path[..at])
        .chain(std::iter::once(path))
        .filter(|prefix| {
            super::editing::known_field(schema, prefix).is_some_and(|field| {
                !field.pointer.is_empty() && !personal::marked(field) && opens_page(field)
            })
        })
        .last()
}

/// The key of a map that covers every key the map doesn't name.
pub const EVERY_OTHER: &str = "default";

/// The keys a map holds, without the members its schema names one by one
/// (those are settings of their own on its page).
pub fn map_keys<'a>(field: &Field, value: Option<&'a Value>) -> Vec<&'a str> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|map| map.keys())
        .filter(|name| super::validation::named(field, name).is_none())
        .map(String::as_str)
        .collect()
}

/// What the row of a setting whose values open their own page says: how
/// many it holds, in the words of what it holds. One with no value reads
/// "Not set", never as an empty list.
pub fn count_summary(field: &Field, value: Option<&Value>) -> String {
    let none = || words::EMPTY_MAP.to_owned();
    match (forms::form(field, Position::Row), value) {
        (_, None) => NOT_SET.into(),
        (Form::List(_), Some(Value::Array(items))) => {
            if items.is_empty() {
                return none();
            }
            let short: Option<Vec<String>> = items
                .iter()
                .map(|item| match item {
                    Value::String(text) if !text.is_empty() => Some(text.clone()),
                    Value::Number(_) => Some(number_text(item)),
                    _ => None,
                })
                .collect();
            match short.map(|items| items.join(", ")) {
                Some(joined) if joined.chars().count() <= SUMMARY_CHARACTERS => joined,
                _ => words::counted(items.len(), words::ITEMS),
            }
        }
        (Form::Map(map), Some(value)) => {
            let keys = map_keys(field, Some(value));
            let every_other = keys.contains(&EVERY_OTHER);
            let named = keys.len() - usize::from(every_other);
            let noun = if map.model_keys {
                words::MODELS
            } else {
                words::KEYS
            };
            match (named, every_other) {
                (0, false) => none(),
                (0, true) => every_other_caption(map.model_keys).into(),
                (n, false) => words::counted(n, noun),
                (n, true) => format!("{}{}", words::counted(n, noun), words::AND_EVERY_OTHER),
            }
        }
        (Form::ReadOnly(_), Some(Value::Array(items))) if items.is_empty() => none(),
        (Form::ReadOnly(_), Some(Value::Array(items))) => {
            words::counted(items.len(), words::ENTRIES)
        }
        (_, Some(other)) => summary(Some(other)),
    }
}

/// The caption beside a map's key that covers every key it doesn't name.
pub fn every_other_caption(model_keys: bool) -> &'static str {
    if model_keys {
        words::EVERY_OTHER_MODEL
    } else {
        words::EVERY_OTHER_KEY
    }
}

/// Where a setting's value comes from. A table's own path has no source
/// when only its parts are set (a per-agent override sets one key inside
/// it), so the table takes the source of its parts: the strongest layer
/// that sets any of them.
pub fn field_source<'a>(show: &'a Show, pointer: &str) -> Option<&'a str> {
    if let Some(source) = show.source_of(pointer) {
        return Some(source);
    }
    let inside = format!("{pointer}/");
    show.sources
        .iter()
        .filter(|(path, _)| path.starts_with(&inside))
        .map(|(_, source)| source.as_str())
        .max_by_key(|source| layer_strength(source))
}

/// Higher layers win over lower ones when Subconscious merges a module's
/// settings, so the highest one that sets a part is the table's source.
fn layer_strength(source: &str) -> u8 {
    match source {
        "default" => 0,
        "user" => 1,
        "workspace" => 2,
        "project" => 3,
        _ => 0,
    }
}

/// A foldable entry has no source or reset of its own; its value lines do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowRole {
    Field(Position),
    Entry,
}

#[derive(Debug, PartialEq)]
pub enum Preview {
    Value(Option<Value>),
    ReadingAbove,
}

impl Preview {
    pub fn notice(&self) -> Option<&'static str> {
        (*self == Self::ReadingAbove).then_some(words::LEVELS_ABOVE_LOADING)
    }
}

/// Draw the default with the same formatter as the value, including vault
/// names for keys, and stage `action` only if the person presses the reset.
#[derive(Debug, PartialEq)]
pub struct DefaultReset {
    pub value: Value,
    pub action: EditAction,
}

/// The level above the one shown that passes a value down to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Everywhere,
    /// The workspace, by its name when the registry gives one.
    Workspace(Option<String>),
}

impl Origin {
    /// How a row names where its value comes from: "From Everywhere", "From
    /// the workspace Atlas", or "From a workspace" with no name.
    pub fn words(&self) -> String {
        match self {
            Self::Everywhere => words::FROM_EVERYWHERE.into(),
            Self::Workspace(Some(name)) => words::from_workspace(name),
            Self::Workspace(None) => words::FROM_UNNAMED_WORKSPACE.into(),
        }
    }
}

/// What a value's row says beside its value about where that value
/// stands: whose it is, that the person changed it, or why there is none
/// this app can use. Each is told apart from the others, so a value no one
/// set, one the reply left out and one left from an earlier read never
/// look alike, and none looks like Off, zero or an empty list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Tag {
    /// The person changed it and the change isn't approved yet.
    Edited,
    /// What the person typed or picked breaks one of the setting's rules:
    /// `range` when the rule is a bound on a number.
    Invalid { range: bool },
    /// The level shown sets it.
    SetHere,
    /// A level above sets it: `from` says which, as the served source
    /// names it, and `words` name it as the row says it, made once from
    /// `from` by [`Tag::inherited`].
    Inherited { from: Origin, words: String },
    /// The module's default.
    Default,
    /// Nothing sets it and no default applies, including when its optional
    /// group has not been configured.
    NotSet,
    /// The reply has no value where the module declares one.
    Unknown,
    /// The reply's value isn't one this setting takes.
    Unreadable,
    /// The value is left from an earlier read, which the latest read of
    /// the level couldn't replace.
    Stale,
}

impl Tag {
    /// The tag of a value `from` passes down, with the words that name it.
    pub fn inherited(from: Origin) -> Self {
        let words = from.words();
        Self::Inherited { from, words }
    }

    /// The words of the tag beside the value.
    pub fn words(&self) -> &str {
        match self {
            Self::Edited => words::TAG_EDITED,
            Self::Invalid { range: true } => words::TAG_OUT_OF_RANGE,
            Self::Invalid { range: false } => words::TAG_NEEDS_FIX,
            Self::SetHere => words::TAG_SET_HERE,
            Self::Inherited { words, .. } => words,
            Self::Default => words::TAG_DEFAULT,
            Self::NotSet => NOT_SET,
            Self::Unknown => words::TAG_UNKNOWN,
            Self::Unreadable => words::TAG_UNREADABLE,
            Self::Stale => words::TAG_STALE,
        }
    }

    /// Why the row has no value this app can use, naming the module whose
    /// reply it is.
    pub fn reason(&self, module: &str) -> Option<String> {
        match self {
            Self::Unknown => Some(words::not_reported(module)),
            Self::Unreadable => Some(words::reported_invalid(module)),
            Self::Stale => Some(words::STALE_VALUE.into()),
            _ => None,
        }
    }

    /// Whether the row may offer its control. A value the reply left out
    /// or one the setting doesn't take is never drawn as a working control
    /// (a switch would read as Off), so it can't be changed until a read
    /// gives a value.
    pub fn usable(&self) -> bool {
        !matches!(self, Self::Unknown | Self::Unreadable)
    }

    /// Whether the row offers to read its module's settings at the level
    /// shown again.
    pub fn read_again(&self) -> bool {
        matches!(self, Self::Unknown | Self::Unreadable | Self::Stale)
    }
}

#[derive(Debug, PartialEq)]
pub struct LevelLine {
    pub preview: Preview,
    pub dot: bool,
    pub source: Option<String>,
    /// The tag beside a value's row; None for rows that hold no value of
    /// their own (groups and map entries) and while a change waits to read
    /// the level above.
    pub tag: Option<Tag>,
    pub remove: bool,
    pub reset: Option<DefaultReset>,
    /// What the row's arrow does when its value is set at the level shown:
    /// it takes that value out. None when nothing is set here.
    pub clear: Option<Clear>,
    pub change_at: Option<&'static str>,
    pub applies: Option<String>,
    /// Whether a level above the one shown, or the module's defaults, holds
    /// a value here: taking this level's value out leaves the row showing
    /// that one, where without it the row (a map's key, say) goes.
    pub falls_back: bool,
}

/// The arrow on a row whose value is set at the level shown: pressing it
/// takes that value out, so the row shows the value of the level above.
#[derive(Debug, PartialEq)]
pub struct Clear {
    /// The value the row shows once this level's is taken out, if any.
    pub value: Option<Value>,
    /// Whose value that is.
    pub from: Above,
}

/// The level a row falls back to when its value is taken out.
#[derive(Debug, PartialEq)]
pub enum Above {
    /// The module's default, under Everywhere.
    Default,
    /// Everywhere's value, under a workspace or a project.
    Everywhere,
    /// The workspace's value, under a project, by the workspace's name
    /// where the registry gives one.
    Workspace(Option<String>),
}

impl Clear {
    /// What pressing the arrow does, in the person's words. `shown` is the
    /// value the row falls back to, written as the row writes values.
    pub fn words(&self, shown: Option<&str>) -> String {
        let Some(value) = shown else {
            return words::PRESS_TO_CLEAR.into();
        };
        match &self.from {
            Above::Default => words::use_default(value),
            Above::Everywhere => words::use_value_of(words::EVERYWHERE, value),
            Above::Workspace(Some(name)) => words::use_value_of(name, value),
            Above::Workspace(None) => words::use_value_of(words::THE_WORKSPACE, value),
        }
    }
}

/// All the rows of one module at the shown level share the same reads and draft.
pub struct LevelRows<'a> {
    key: &'a DraftKey,
    schema: &'a Schema,
    shown: &'a Show,
    pair: Option<&'a ShowPair>,
    draft: Option<&'a Draft>,
    workspaces: &'a [Workspace],
    /// Whether `shown` is left from an earlier read the latest couldn't
    /// replace.
    stale: bool,
}

impl<'a> LevelRows<'a> {
    pub fn new(
        state: &'a SettingsState,
        reads: &'a levels::Reads,
        key: &'a DraftKey,
        workspaces: &'a [Workspace],
    ) -> Option<Self> {
        Some(Self {
            key,
            schema: state.schemas.get(&key.module_id)?.as_ref().ok()?,
            shown: reads.shown(state, key)?,
            pair: reads.pair(state, key),
            draft: state.drafts.get(key),
            workspaces,
            stale: reads.stale(state, key),
        })
    }

    /// The value the row at `path` shows: the draft's preview over the
    /// level shown, or what the level reads as with no draft. What a
    /// change waits to read from the level above has no value yet.
    fn preview(&self, path: &str) -> Preview {
        let edits = self.draft.map_or(&[][..], Draft::held);
        let covering = edits.iter().find(|edit| under(&edit.path, path));
        let remove_preview = covering.is_some_and(|edit| edit.action == EditAction::Remove);
        let enclosed_remove = edits
            .iter()
            .any(|edit| under(path, &edit.path) && edit.action == EditAction::Remove);
        if self.pair.is_none() && (remove_preview || enclosed_remove) {
            return Preview::ReadingAbove;
        }
        if let Some((field, owner)) = personal::value_target(self.key, self.schema, path) {
            return Preview::Value(
                project_rows::preview(self.shown, field, owner, self.draft)
                    .and_then(|value| value.pointer(&path[owner.len()..]))
                    .cloned(),
            );
        }
        Preview::Value(match (self.draft, self.pair) {
            (Some(draft), Some(pair)) => draft.preview(self.schema, pair, path),
            _ => match covering.map(|edit| (&edit.action, edit.path.as_str())) {
                Some((EditAction::Set(value), ancestor)) => {
                    value.pointer(&path[ancestor.len()..]).cloned()
                }
                _ => self
                    .draft
                    .and_then(|draft| draft.working_copy(path))
                    .or_else(|| self.shown.value_at(path))
                    .cloned(),
            },
        })
    }

    /// The value a setting has at the level shown with the person's
    /// unapproved changes in it: what a row shows, or, while a change waits
    /// to read the level above, the value the level last read. The module's
    /// defaults count, as the daemon's effective value holds them.
    pub fn value(&self, path: &str) -> Option<Value> {
        match self.preview(path) {
            Preview::Value(value) => value,
            Preview::ReadingAbove => match personal::value_target(self.key, self.schema, path) {
                Some((field, owner)) => project_rows::preview(self.shown, field, owner, None)
                    .and_then(|value| value.pointer(&path[owner.len()..]))
                    .cloned(),
                None => self.shown.value_at(path).cloned(),
            },
        }
    }

    /// The pointers of the module's settings and groups its marks hide now
    /// at the level shown: those it never shows, and those whose shown-when
    /// condition the value they name doesn't meet, with the person's
    /// unapproved changes counted.
    pub fn hidden(&self) -> BTreeSet<String> {
        super::dependencies::hidden_now(self.schema, &|path| self.value(path))
    }

    /// Why the list at `path` can't be changed at the level shown, when it
    /// sits inside another list's item: see
    /// [`super::editing::nested_refusal`].
    pub fn list_refusal(&self, path: &str) -> Option<String> {
        let outer = super::editing::outermost_list(self.schema, path)?;
        super::editing::nested_refusal(
            self.schema,
            &self.key.level,
            path,
            self.value(outer).as_ref(),
        )
    }

    /// What the module's settings need that this computer lacks, as the
    /// daemon said with the settings the level shows.
    pub fn needs(&self) -> super::dependencies::Needs<'a> {
        super::dependencies::Needs::new(self.schema, &self.shown.dependencies)
    }

    /// `path` is the actual pointer; a map's entry schema has a template pointer.
    pub fn line(&self, field: &Field, path: &str, role: RowRole, module: &str) -> LevelLine {
        let value_line = matches!(role, RowRole::Field(position) if matches!(
            forms::form(field, position), Form::Scalar(_) | Form::List(_) | Form::Json | Form::Key
        ));
        if value_line && let Some((_, owner)) = personal::value_target(self.key, self.schema, path)
        {
            return self.personal_line(field, path, owner, module);
        }
        let entry = role == RowRole::Entry;
        // A map's key has its own source, as the daemon reports one for
        // each key: never the map's, which may belong to another key.
        let map_key = map_key(self.schema, path);
        // A map's key whose value is itself a map shows no value of its
        // own, yet the key is one thing the person's file sets and can take
        // out whole, as an entry of named settings is.
        let keyed_map = map_key && matches!(forms::form(field, Position::Row), Form::Map(_));
        let edits = self.draft.map_or(&[][..], Draft::held);
        let covering = edits.iter().find(|edit| under(&edit.path, path));
        let remove_preview = covering.is_some_and(|edit| edit.action == EditAction::Remove);
        let preview = self.preview(path);
        let value = match &preview {
            Preview::Value(value) => value.as_ref(),
            Preview::ReadingAbove => None,
        };
        let selected = self
            .key
            .level
            .document(self.shown)
            .and_then(|doc| doc.pointer(path));
        let set_by_draft = covering.is_some_and(|edit| matches!(edit.action, EditAction::Set(_)))
            && value.is_some()
            || edits
                .iter()
                .any(|edit| under(path, &edit.path) && matches!(edit.action, EditAction::Set(_)));
        let shown_source = row_source(self.schema, self.shown, path, value_line);
        let own_source = if entry || map_key {
            field_source(self.shown, path)
        } else {
            shown_source.filter(|_| value.is_some())
        };
        let dot = (value_line || entry || keyed_map)
            && !remove_preview
            && (set_by_draft
                || (covering.is_none()
                    && (selected.is_some() || own_source == Some(self.key.level.layer()))));
        let source = if !value_line || dot || value.is_none() {
            None
        } else if remove_preview {
            self.pair.and_then(|pair| {
                self.source(
                    &pair.above,
                    row_source(self.schema, &pair.above, path, true),
                )
            })
        } else if map_key {
            self.source(self.shown, field_source(self.shown, path))
        } else {
            self.source(self.shown, shown_source)
        };

        // A stale pair could stage a no-op or check permission against a
        // different document, so only a fresh pair can offer Remove.
        let remove = (dot || self.draft.is_some_and(|draft| draft.is_new_key(path)))
            && self.pair.is_some_and(|pair| {
                permitted(self.schema, self.key, pair, path, &EditAction::Remove)
            });
        // The number from 0 to 1 a Fonso goes by for unanswered questions
        // never offers to set the default at the level shown: that would
        // save 0 there. Its arrow only takes out a value set at that level.
        let reset = (value_line
            && value.is_some()
            && !super::autonomy::eligible(&self.key.module_id, field))
        .then(|| {
            self.reset(
                field,
                path,
                value?,
                covering.is_some_and(|edit| {
                    edit.path != path && matches!(edit.action, EditAction::Set(_))
                }),
            )
        })
        .flatten();
        // A value set here is taken out by the same arrow; Remove stays for
        // list items and map keys, which the row's own value isn't. The
        // arrow shows only while pressing it would change what the row
        // shows: under Everywhere, while the value differs from the
        // module's default.
        let clear = self
            .pair
            .filter(|_| value_line && remove)
            .map(|pair| self.clear(field, path, pair))
            // A map's key with nothing to fall back to is taken out by its
            // bin, which says the key goes, never by an arrow.
            .filter(|clear| clear.value.as_ref() != value && (clear.value.is_some() || !map_key));
        let falls_back = self.pair.is_some_and(|pair| {
            pair.above.value_at(path).is_some() || (!map_key && field.default.is_some())
        });
        let tag = value_line
            .then(|| self.tag(field, path, &preview, own_source.or(shown_source), dot))
            .flatten();
        LevelLine {
            preview,
            dot,
            source,
            tag,
            remove,
            reset,
            clear,
            change_at: change_at(self.schema, &self.key.level, path),
            applies: apply_line(field, module),
            falls_back,
        }
    }

    fn personal_line(&self, field: &Field, path: &str, owner: &str, module: &str) -> LevelLine {
        let preview = self.preview(path);
        let saved = project_rows::saved(self.shown, path).is_some();
        let edit = self
            .draft
            .and_then(|draft| draft.held().iter().find(|edit| edit.path == owner));
        let removing = edit.is_some_and(|edit| edit.action == EditAction::Remove);
        let dot = !removing && (saved || edit.is_some());
        // Reset takes out a saved member even when it already shows the
        // default. An unsaved choice is undone with the draft controls.
        let remove = path == owner
            && saved
            && !removing
            && self.pair.is_some_and(|pair| {
                permitted(self.schema, self.key, pair, path, &EditAction::Remove)
            });
        let clear = remove.then(|| Clear {
            value: field.default.clone(),
            from: Above::Default,
        });
        let tag = self.tag(field, path, &preview, Some("default"), dot);
        LevelLine {
            preview,
            dot,
            source: None,
            tag,
            remove,
            reset: None,
            clear,
            change_at: None,
            applies: apply_line(field, module),
            falls_back: path == owner && field.default.is_some(),
        }
    }

    /// The tag of the value row at `path`, whose value the row previews as
    /// `preview` and the shown read says `source` sets. `here` is whether
    /// the level shown sets it.
    fn tag(
        &self,
        field: &Field,
        path: &str,
        preview: &Preview,
        source: Option<&str>,
        here: bool,
    ) -> Option<Tag> {
        // A value the setting doesn't take is never shown as one, whatever
        // the draft holds: a list the person changed still carries an item
        // the reply wrote wrong, and that item stays unavailable. A new key
        // or item the person added holds a blank until it gets its first
        // value; that blank is theirs to fill, not a value the reply gave.
        if let Preview::Value(Some(value)) = preview
            && !takes_value(field, value)
            && !self.draft.is_some_and(|draft| draft.waiting(path))
        {
            return Some(Tag::Unreadable);
        }
        if let Some(draft) = self.draft {
            // An emptied box of the number Fonsos go by for unanswered
            // questions shows no error, so it reads as edited.
            if let Some(issue) = draft
                .issues()
                .values()
                .find(|issue| under(path, &issue.path) && issue.reason != super::autonomy::EMPTIED)
            {
                return Some(Tag::Invalid {
                    range: super::validation::bound_reason(field, &issue.reason),
                });
            }
            let edited = draft
                .held()
                .iter()
                .any(|edit| under(&edit.path, path) || under(path, &edit.path))
                || draft.typed_text(path).is_some()
                || draft.waiting(path);
            if edited {
                return Some(Tag::Edited);
            }
        }
        let Preview::Value(value) = preview else {
            return None;
        };
        let tag = self.read_tag(field, path, value.as_ref(), source, here);
        // Values left from an earlier read say so; one the reply left out,
        // or one the setting doesn't take, keeps saying why it has no
        // control.
        if self.stale && tag.as_ref().is_none_or(Tag::usable) {
            return Some(Tag::Stale);
        }
        tag
    }

    /// What the read says of the value at `path`: whose it is, or why there
    /// is none to use. None for a value whose source the read doesn't give:
    /// the row claims nothing about it.
    fn read_tag(
        &self,
        field: &Field,
        path: &str,
        value: Option<&Value>,
        source: Option<&str>,
        here: bool,
    ) -> Option<Tag> {
        let Some(value) = value else {
            // A map or list item's template default is only a starting
            // point. A named setting's default applies once its group exists.
            let expected = field.pointer == path
                && (self.shown.default_of(path).is_some()
                    || (field.default.is_some() && !self.unset_group(path)));
            return Some(if expected { Tag::Unknown } else { Tag::NotSet });
        };
        if !takes_value(field, value) {
            return Some(Tag::Unreadable);
        }
        if here {
            return Some(Tag::SetHere);
        }
        match source {
            Some("default") => Some(Tag::Default),
            Some(layer) if layer == self.key.level.layer() => Some(Tag::SetHere),
            other => self.origin(self.shown, other).map(Tag::inherited),
        }
    }

    /// Only the first missing group matters. An optional group can itself
    /// contain required groups with defaults; none takes effect until a
    /// layer sets the outer group. A missing required group, or one the
    /// reply says a layer provided, is not evidence that the field is unset.
    fn unset_group(&self, path: &str) -> bool {
        let mut parent: Option<&Field> = None;
        let mut tail = path;
        while let Some((_, name, rest)) = split(tail) {
            if rest.is_empty() {
                break;
            }
            let pointer = &path[..path.len() - rest.len()];
            let fields = parent.map_or(&self.schema.fields, |group| &group.children);
            let Some(group) = fields.iter().find(|f| f.pointer == pointer) else {
                return false;
            };
            if group.kind != crate::wire::settings::FieldKind::Object {
                return false;
            }
            match self.shown.value_at(pointer) {
                Some(Value::Object(_)) => parent = Some(group),
                Some(_) => return false,
                None => {
                    let required = match parent {
                        Some(p) => p.required_properties.contains(&name),
                        None => self
                            .schema
                            .raw
                            .get("required")
                            .and_then(Value::as_array)
                            .is_some_and(|names| names.iter().any(|key| key == &name)),
                    };
                    return !required
                        && group.default.is_none()
                        && self.shown.source_of(pointer).is_none()
                        && self.shown.source_of(path).is_none()
                        && self
                            .shown
                            .layers
                            .iter()
                            .all(|layer| layer.document.pointer(pointer).is_none());
                }
            }
            tail = rest;
        }
        false
    }

    fn clear(&self, field: &Field, path: &str, pair: &ShowPair) -> Clear {
        let from = match &self.key.level {
            Level::User => Above::Default,
            Level::Workspace(_) => Above::Everywhere,
            Level::Project(_) => match field_source(&pair.above, path) {
                Some("workspace") => Above::Workspace(self.workspace_name(&pair.above)),
                _ => Above::Everywhere,
            },
        };
        // A map's key falls back only to a value a level above holds: the
        // default its schema declares for every key is what a new key
        // starts at, not a value the key returns to.
        let declared = (!map_key(self.schema, path))
            .then(|| field.default.clone())
            .flatten();
        Clear {
            value: pair.above.value_at(path).cloned().or(declared),
            from,
        }
    }

    /// The name of the workspace whose layer `show` reads, where the
    /// registry names it.
    fn workspace_name(&self, show: &Show) -> Option<String> {
        show.layers
            .iter()
            .find(|layer| layer.layer == "workspace")
            .and_then(|layer| layer.workspace_id.as_deref())
            .and_then(|id| {
                self.workspaces
                    .iter()
                    .find(|w| w.workspace_id.as_deref() == Some(id))
            })
            .filter(|workspace| !workspace.name.trim().is_empty())
            .map(|workspace| workspace.name.clone())
    }

    /// The level above the shown one that `source`, as the read serves it,
    /// names; None for the default, the level shown, or no source.
    fn origin(&self, show: &Show, source: Option<&str>) -> Option<Origin> {
        match source {
            Some("user") if self.key.level != Level::User => Some(Origin::Everywhere),
            Some("workspace") if !matches!(self.key.level, Level::Workspace(_)) => {
                Some(Origin::Workspace(self.workspace_name(show)))
            }
            _ => None,
        }
    }

    fn source(&self, show: &Show, source: Option<&str>) -> Option<String> {
        self.origin(show, source).map(|from| from.words())
    }

    fn reset(
        &self,
        field: &Field,
        path: &str,
        value: &Value,
        inside_set: bool,
    ) -> Option<DefaultReset> {
        let pair = self.pair?;
        // A map's key has only the default the module ships for it; the one
        // its schema declares for every key is where a new key starts.
        let declared = (!map_key(self.schema, path))
            .then_some(field.default.as_ref())
            .flatten();
        let default = declared.or_else(|| self.shown.default_of(path))?;
        if default == value {
            return None;
        }
        let above = pair.above.value_at(path).or(declared);
        // A Set on an enclosing entry owns its members. Taking a member out
        // of that Set doesn't preview an inherited value inside the entry.
        let action = if above == Some(default) && !inside_set {
            EditAction::Remove
        } else {
            if validate(field, default, path).is_some() {
                return None;
            }
            EditAction::Set(default.clone())
        };
        permitted(self.schema, self.key, pair, path, &action).then(|| DefaultReset {
            value: default.clone(),
            action,
        })
    }
}

fn under(parent: &str, path: &str) -> bool {
    path.strip_prefix(parent)
        .is_some_and(|tail| tail.is_empty() || tail.starts_with('/'))
}

/// Whether a row with a control of its own (a scalar or a list) can show
/// `value` in it: a value of another kind, or none of its choices, can't.
fn takes_value(field: &Field, value: &Value) -> bool {
    !matches!(
        forms::form(field, Position::Row),
        Form::Scalar(_) | Form::List(_)
    ) || super::validation::takes(field, value)
}

/// Whether the value at `path` is drawn on the page of the setting at
/// `page`, or on its module's page when `page` is None: on the page of the
/// deepest setting around it whose values open a page, and, for a setting
/// whose own values open a page, on that page too, which changes it as a
/// whole. A table's page draws the values of every one of its columns.
/// A person's press acts only on a setting drawn where the window is now.
pub fn drawn_on(schema: &Schema, page: Option<&str>, path: &str) -> bool {
    let parent = path.rfind('/').filter(|at| *at > 0).map(|at| &path[..at]);
    let around = parent.and_then(|parent| owner_page(schema, parent));
    let own = super::editing::known_field(schema, path)
        .filter(|field| !field.pointer.is_empty() && opens_page(field))
        .map(|_| path);
    if page == around || own.is_some_and(|own| page == Some(own)) {
        return true;
    }
    let Some(page) = page else {
        return false;
    };
    super::editing::known_field(schema, page)
        .and_then(|field| forms::table_at(&schema.fields, field, page))
        .is_some_and(|table| {
            forms::table_columns(&schema.fields, table)
                .iter()
                .any(|column| [around, own].contains(&Some(column.pointer.as_str())))
        })
}

/// The entry of a map of named settings, on the page of the setting at
/// `page`, that `path` is or lies in: its controls are drawn only while
/// that entry is open. None when `path` is in no such entry.
pub fn entry_of<'p>(schema: &Schema, page: Option<&str>, path: &'p str) -> Option<&'p str> {
    let page = page?;
    let rest = path.strip_prefix(page)?.strip_prefix('/')?;
    let token = rest.split('/').next()?;
    let field = super::editing::known_field(schema, page)?;
    let name = token.replace("~1", "/").replace("~0", "~");
    let Form::Map(map) = forms::form(field, Position::Row) else {
        return None;
    };
    (matches!(map.entry(), Form::Object | Form::Switches)
        && super::validation::named(field, &name).is_none())
    .then(|| &path[..page.len() + 1 + token.len()])
}

/// Whether `path` is one key of a map: its parent's form is a map and the
/// key isn't one of the members the map's schema names.
pub fn map_key(schema: &Schema, path: &str) -> bool {
    let Some(at) = path.rfind('/').filter(|at| *at > 0) else {
        return false;
    };
    let Some(parent) = super::editing::known_field(schema, &path[..at]) else {
        return false;
    };
    let name = path[at + 1..].replace("~1", "/").replace("~0", "~");
    matches!(forms::form(parent, Position::Row), Form::Map(_))
        && super::validation::named(parent, &name).is_none()
}

/// Opaque JSON and key values can have a source for their members rather
/// than for the whole value. Ordinary object and map rows do not borrow it.
/// A value inside a list, or inside an opaque value, has the source of that
/// whole value, which the daemon reports as one: a list is set whole. No
/// value takes the source of a map or an object around it, which belongs
/// to whichever of its members a layer sets.
fn row_source<'a>(
    schema: &Schema,
    show: &'a Show,
    path: &str,
    value_line: bool,
) -> Option<&'a str> {
    let source = if value_line {
        field_source(show, path)
    } else {
        show.source_of(path)
    };
    source.or_else(|| {
        // From the nearest ancestor out, never the root.
        path.rmatch_indices('/')
            .filter(|(at, _)| *at > 0)
            .map(|(at, _)| &path[..at])
            .filter(|ancestor| {
                super::editing::known_field(schema, ancestor).is_some_and(|field| {
                    field.kind == crate::wire::settings::FieldKind::Array
                        || matches!(forms::form(field, Position::Row), Form::Json | Form::Key)
                })
            })
            .find_map(|ancestor| show.source_of(ancestor))
    })
}

/// The same enclosing layer restrictions as staging uses, in the person's words.
pub fn change_at(schema: &Schema, level: &Level, path: &str) -> Option<&'static str> {
    if allowed_field(schema, level, path).is_some() {
        return None;
    }
    let can = |level| allowed_field(schema, &level, path).is_some();
    Some(
        match (
            can(Level::User),
            can(Level::Workspace(String::new())),
            can(Level::Project(String::new())),
        ) {
            (true, false, false) => words::ONLY_EVERYWHERE,
            (false, true, false) => words::ONLY_WORKSPACE,
            (false, false, true) => words::ONLY_PROJECT,
            (true, true, false) => words::EVERYWHERE_AND_WORKSPACE,
            (true, false, true) => words::EVERYWHERE_AND_PROJECT,
            (false, true, true) => words::WORKSPACE_AND_PROJECT,
            _ => words::NOT_HERE_YET,
        },
    )
}

/// Whether the setting at `path` can be changed only under Everywhere
/// while `level` is a workspace or a project. A page at such a level
/// leaves these out and links once to Everywhere instead of greying each.
pub fn only_everywhere(schema: &Schema, level: &Level, path: &str) -> bool {
    let can = |level: &Level| allowed_field(schema, level, path).is_some();
    *level != Level::User
        && !personal::under_marked(schema, path)
        && !can(level)
        && can(&Level::User)
        && !can(&Level::Workspace(String::new()))
        && !can(&Level::Project(String::new()))
}

fn apply_line(field: &Field, module: &str) -> Option<String> {
    field
        .apply
        .as_deref()
        .filter(|apply| *apply != "live")
        .and_then(|apply| apply_label(apply, module))
}

/// When a change takes effect, in the person's words, or nothing for an
/// apply class this app does not know: it makes no claim it can't back.
/// An unknown class is logged once for each module and class.
pub fn apply_label(apply: &str, module: &str) -> Option<String> {
    Some(match apply {
        "live" => "Applies at once".into(),
        "module_restart" => format!("Applies after {module} restarts"),
        "daemon_restart" => "Restarts CortexKit".into(),
        "next_supervision" => format!("Applies when {module} next starts"),
        "route_rebind" => "Applies to new connections".into(),
        "new_sessions" => "Applies to new chats".into(),
        other => {
            if first_unknown_apply(module, other) {
                crate::log_line!(
                    "settings: {module} declares x-ck-apply {other:?}, which this app doesn't know; its rows say nothing about when a change applies"
                );
            }
            return None;
        }
    })
}

static UNKNOWN_APPLY: Mutex<BTreeSet<(String, String)>> = Mutex::new(BTreeSet::new());

/// Whether this module's unknown apply class is seen for the first time.
fn first_unknown_apply(module: &str, apply: &str) -> bool {
    UNKNOWN_APPLY
        .lock()
        .map(|mut seen| seen.insert((module.to_owned(), apply.to_owned())))
        .unwrap_or(false)
}

/// Pane widths below this many points put each control under its words.
pub const NARROW: f32 = 600.;
/// How many options a narrow pane shows side by side before using a menu.
pub const NARROW_CHOICES: usize = 3;
/// The room a segmented choice gives each option besides its words.
pub const SEGMENT_PADDING: f32 = 22.;

/// Whether a choice's options become a menu: in a narrow pane when there
/// are more than three, and in any pane when the options side by side are
/// wider than `column`. `measure` gives a label's width in points.
pub fn choice_as_menu(
    labels: &[String],
    column: f32,
    narrow: bool,
    measure: impl Fn(&str) -> f32,
) -> bool {
    if narrow && labels.len() > NARROW_CHOICES {
        return true;
    }
    let width: f32 = labels
        .iter()
        .map(|label| measure(label) + SEGMENT_PADDING)
        .sum();
    width > column
}

/// One group of a module's page, as the list down the left names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The group's key: its path, or "" for General.
    pub key: String,
    /// The name the list shows.
    pub label: String,
}

/// Pages in the new module navigation: General first if loose settings
/// exist, then each group declared by the shape rule.
pub fn form_groups(fields: &[Field]) -> Vec<Group> {
    group_names(super::form_sections(fields))
}

fn group_names(sections: Vec<Section<'_>>) -> Vec<Group> {
    sections
        .into_iter()
        .map(|section| Group {
            key: section.key,
            label: section.title,
        })
        .collect()
}

/// A setting's description and, for a map whose values share one schema
/// (Magic Context's execute threshold per model), that schema's
/// description once after it: the rows of the map's keys say none, so the
/// same words don't repeat under every key.
pub fn description(field: &Field) -> Option<String> {
    let shared = match forms::form(field, Position::Row) {
        Form::Map(map) if matches!(map.entry(), Form::Scalar(_)) => {
            map.value.description.as_deref()
        }
        _ => None,
    };
    match (field.description.as_deref(), shared) {
        (Some(own), Some(shared)) if own != shared => Some(format!("{own} {shared}")),
        (own, shared) => own.or(shared).map(str::to_owned),
    }
}

/// A setting's spoken value, using the option's name for a choice, digit
/// groups for a number, and "None" for an empty list.
pub fn spoken_value(field: &Field, value: Option<&Value>) -> String {
    match (forms::form(field, Position::Row), value) {
        (_, None) => NOT_SET.into(),
        (Form::Scalar(forms::Scalar::Switch), Some(Value::Bool(true))) => "On".into(),
        (Form::Scalar(forms::Scalar::Switch), Some(Value::Bool(false))) => "Off".into(),
        (Form::Scalar(forms::Scalar::Menu), Some(value)) => choice_label(field, value),
        (Form::Scalar(forms::Scalar::Number), Some(value)) => field_text(field, value),
        (Form::List(_), Some(Value::Array(items))) if items.is_empty() => words::EMPTY_MAP.into(),
        (Form::List(_), Some(Value::Array(items))) => value_count(items.len()),
        (Form::Json | Form::ReadOnly(_), value) => summary(value),
        (_, Some(value)) => text_of(value),
    }
}

/// What decides, besides the page itself, which of a module's settings a
/// window draws now: the depth switch, the setting a search led the window
/// to, which shows whatever the switch shows, and each setting's value at
/// the level shown with the person's unapproved changes, which a
/// shown-when condition reads.
pub struct Sight<'a> {
    pub at: super::depth::Depth,
    pub reveal: Option<&'a str>,
    pub value_of: &'a dyn Fn(&str) -> Option<Value>,
}

/// The pointer of `child`, a member of the setting at `path` whose schema
/// is `parent`. Inside a map's entry or a list's item the schema's own
/// pointers are relative to it, so only `path` names the entry.
pub fn member_path(parent: &Field, path: &str, child: &Field) -> String {
    format!(
        "{path}{}",
        child
            .pointer
            .strip_prefix(&parent.pointer)
            .unwrap_or(&child.pointer)
    )
}

/// Whether the row of `child`, a member of the setting at `path` whose
/// schema is `parent`, is drawn inside that setting's row now: the module
/// doesn't hide it, its shown-when condition holds, and the switch's depth
/// or a search's reveal shows it. A member of a map's entry shares its
/// schema with every other entry, so a condition naming no one entry is
/// not read for it. A search that led to a group drawn as its one
/// setting's row ([`single_control`]) reveals that setting.
pub fn member_shows(
    schema: &Schema,
    path: &str,
    parent: &Field,
    child: &Field,
    sight: &Sight<'_>,
) -> bool {
    let actual = member_path(parent, path, child);
    !personal::marked(child)
        && !super::dependencies::hidden(child)
        && (actual != child.pointer || super::dependencies::shows(child, sight.value_of))
        && (super::depth::shows(child, super::depth::level_at(schema, path), sight.at)
            || super::depth::holds(&actual, sight.reveal)
            || (super::depth::holds(path, sight.reveal)
                && single_control(parent).is_some_and(|only| only.pointer == child.pointer)))
}

/// Whether the control for the setting at `path` is drawn now on the page
/// of the setting at `page`, or on the module's page when `page` is None,
/// by the rules that lay the page out: on the module's page, the row
/// holding it is in a section that isn't folded (`folded`), shows at the
/// switch's depth or holds the search's reveal, isn't hidden by its own or
/// its group's shown-when condition, and isn't one only Everywhere can
/// change at `level`; on a setting's own page, the entry or member holding
/// it shows. Every member on the way to `path` inside a row shows too. No
/// page but a project's draws a setting only a project can change
/// ([`outside_project`]).
/// Only the fields along `path` and their siblings are read, never every
/// setting of the module. [`drawn_on`] says which page draws `path` at all.
pub fn shown_now(
    schema: &Schema,
    level: &Level,
    page: Option<&str>,
    path: &str,
    folded: &dyn Fn(&str) -> bool,
    sight: &Sight<'_>,
) -> bool {
    if outside_project(schema, level, path)
        || personal::under_marked(schema, path)
        || page.is_some_and(|page| personal::under_marked(schema, page))
    {
        return false;
    }
    let Some(page) = page else {
        return row_shown(schema, level, path, folded, sight);
    };
    let Some(field) = super::editing::known_field(schema, page) else {
        return true;
    };
    let Some(token) = path
        .strip_prefix(page)
        .and_then(|rest| rest.strip_prefix('/'))
        .and_then(|rest| rest.split('/').next())
    else {
        // The page's own setting, or a table's other column.
        return true;
    };
    let Form::Map(map) = forms::form(field, Position::Row) else {
        return true;
    };
    let name = token.replace("~1", "/").replace("~0", "~");
    if let Some(named) = super::validation::named(field, &name) {
        // A member the map's schema names is drawn above its keys.
        return member_shows(schema, page, field, named, sight)
            && members_shown(schema, named, &member_path(field, page, named), path, sight);
    }
    if matches!(map.entry(), Form::Object | Form::Switches) {
        let entry = &path[..page.len() + 1 + token.len()];
        return members_shown(schema, map.value, entry, path, sight);
    }
    true
}

/// The module page's part of [`shown_now`].
fn row_shown(
    schema: &Schema,
    level: &Level,
    path: &str,
    folded: &dyn Fn(&str) -> bool,
    sight: &Sight<'_>,
) -> bool {
    let Some((index, top)) = schema
        .fields
        .iter()
        .enumerate()
        .find(|(_, field)| under(&field.pointer, path))
    else {
        return false;
    };
    if top.pointer == crate::panes::spending::settings::ROOT {
        return false;
    }
    // A group's children form a section. Loose fields belong to General.
    // Borrow the fields: most presses don't need to inspect any siblings.
    let (section, parent, row, earlier) = if super::is_form_group(top) {
        if !super::dependencies::shows(top, sight.value_of) {
            return false;
        }
        if path == top.pointer {
            return true;
        }
        let Some((at, row)) = top
            .children
            .iter()
            .enumerate()
            .find(|(_, field)| under(&field.pointer, path))
        else {
            return false;
        };
        (
            top.pointer.as_str(),
            super::depth::declared(top),
            row,
            &top.children[..at],
        )
    } else {
        ("", None, top, &schema.fields[..index])
    };
    let eligible = |field: &Field| {
        field.pointer != crate::panes::spending::settings::ROOT
            && super::dependencies::shows(field, sight.value_of)
            && !only_everywhere(schema, level, &field.pointer)
            && !outside_project(schema, level, &field.pointer)
    };
    // The page filters conditions and scope *before* grouping columns
    // into tables, then applies depth to the surviving row.
    if let Some(table) = forms::table_of(row)
        && earlier
            .iter()
            .any(|field| forms::table_of(field) == Some(table) && eligible(field))
    {
        return false;
    }
    eligible(row)
        && super::depth::row_shows(row, parent, sight.at, sight.reveal)
        && !folded(section)
        && members_shown(schema, row, &row.pointer, path, sight)
}

/// Whether every member on the way from the setting at `at`, whose schema
/// is `field`, to `path` is drawn inside its row. A setting whose values
/// are drawn elsewhere (its own page, an opaque value) ends the way.
fn members_shown(schema: &Schema, field: &Field, at: &str, path: &str, sight: &Sight<'_>) -> bool {
    let (mut field, mut at) = (field, at.to_owned());
    while at != path
        && matches!(
            forms::form(field, Position::Row),
            Form::Object | Form::Switches | Form::Group
        )
    {
        let Some(child) = field
            .children
            .iter()
            .find(|child| under(&member_path(field, &at, child), path))
        else {
            break;
        };
        if !member_shows(schema, &at, field, child, sight) {
            return false;
        }
        at = member_path(field, &at, child);
        field = child;
    }
    true
}

#[cfg(test)]
mod census_tests;
#[cfg(test)]
mod placement_tests;
#[cfg(test)]
mod project_settings_tests;
#[cfg(test)]
mod task_settings_tests;
#[cfg(test)]
mod tests;
