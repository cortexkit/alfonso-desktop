//! The rules of the persona editor's preview that hold without a window:
//! the request it sends (the editor's draft as one flat persona, against a
//! sample setup or a named Fonso's own setup), what a comparison may set
//! side by side, which lines of a pair's two answers differ, the sample
//! setup's settings, and where a template problem points.
//!
//! The preview shows what the service renders with `persona.preview`:
//! the persona's instructions, never an answer made up for them. Which
//! answers may show, and when an earlier one is dropped, is the opening's
//! preview freshness (`persona_authoring::preview`); nothing here changes
//! it, and nothing here renders a template.

use std::ops::Range;

use serde_json::Value;

use super::condition::Instructions;
use super::options::Options;
use crate::panes::persona_authoring::{Dimension, PreviewInputs, Side};
use crate::panes::persona_editor::draft::{Draft, Field};
use crate::panes::persona_editor::lists::Lists;
use crate::wire::persona_authoring::preview::{
    AgentId, ContextKeys, FlatPreview, PreviewDraft, SampleContext, Source, Target,
};
use crate::wire::persona_authoring::private::{Blocked, FlatDraft, InstalledSelection};
use crate::wire::persona_authoring::{Diagnostic, OptionDef};

// --- Words ------------------------------------------------------------------------

/// The comparison's controls and note.
pub const COMPARE: &str = "Compare";
pub const SAMPLE_SETUP_BUTTON: &str = "Sample setup\u{2026}";
pub const NOTE: &str =
    "Other options use their defaults. Preview does not start a chat or save changes.";
pub const DONE: &str = "Done";
/// A tool's two sides, and what a tool reads as in the Compare picker.
pub const UNAVAILABLE: &str = "Unavailable";
pub const AVAILABLE: &str = "Available";
const TOOL: &str = "Tool";
/// The comparison's side pickers, as spoken.
pub const LEFT: &str = "Left side";
pub const RIGHT: &str = "Right side";

/// The words of a preview that isn't shown yet, or can't be.
pub const WAITING: &str = "Previewing\u{2026}";
pub const NO_NAME: &str = "Give the persona a name in Overview to preview it.";
pub const NOT_KNOWN: &str =
    "Parts of this persona haven\u{2019}t been read yet, so it can\u{2019}t be previewed.";
pub const BLOCKED: &str =
    "The persona this one builds on isn\u{2019}t installed here, so it can\u{2019}t be previewed.";
pub const FAILED: &str = "The preview didn\u{2019}t come back.";
pub const NOT_CONNECTED: &str = "This computer isn\u{2019}t connected, so nothing was previewed.";
pub const PREVIEW_AGAIN: &str = "Preview again";
pub const OUTDATED: &str = "The preview is out of date.";
/// A named Fonso is previewed alone: its setup can change between two
/// previews, so two of its answers would not differ in one thing only.
pub const ALONE: &str = "A Fonso\u{2019}s own setup is previewed on its own, not compared.";
pub const NOTHING_TO_COMPARE: &str = "Nothing to compare";

/// The settings of what a preview renders against.
pub const SETTINGS_TITLE: &str = "Preview settings";
pub const USE_VALUES_FROM: &str = "Use values from";
pub const SAMPLE_SETUP: &str = "Sample setup";
pub const CHOOSE_FONSO: &str =
    "Choose a Fonso instead to use its current setup without changing it.";
pub const SETTINGS_NOTE: &str = "These values are for preview only. Nothing here changes access.";
/// The parts of the sample setup with no editor yet: listed, and not
/// available.
pub const PARTS: [&str; 5] = [
    "Tools\u{2026}",
    "Modules\u{2026}",
    "Settings\u{2026}",
    "Role\u{2026}",
    "Environment\u{2026}",
];
pub const NOT_AVAILABLE_YET: &str = "not available yet";
pub const BACK: &str = "Back";
pub const PREVIEW: &str = "Preview";

/// A template problem's title and lines.
pub const PROBLEM_TITLE: &str = "Check the instructions";
pub const CHECK_OPTION: &str = "Check the option ID in Options. Your draft is unchanged.";
pub const UNCHANGED: &str = "Your draft is unchanged.";

/// "Line 7".
pub fn line_words(line: u32) -> String {
    format!("Line {line}")
}

/// "Back to line 7".
pub fn back_to_line(line: u32) -> String {
    format!("Back to line {line}")
}

/// "The option “lenght” isn’t defined."
pub fn undeclared_words(id: &str) -> String {
    format!("The option \u{201c}{id}\u{201d} isn\u{2019}t defined.")
}

// --- What is previewed --------------------------------------------------------------

/// A part of the editor's persona that isn't known, so no preview of it
/// can be asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unknown {
    /// What was typed as the name isn't one a persona may have.
    Name,
    Title,
    Summary,
    BuildsOn,
    Lists,
    Options,
    Instructions,
}

/// What a preview can't show yet, in words: a name to give, or parts not
/// read.
pub fn unknown_words(unknown: &[Unknown]) -> &'static str {
    if unknown == [Unknown::Name] {
        NO_NAME
    } else {
        NOT_KNOWN
    }
}

/// The editor's persona as it is now, as one flat persona: every part the
/// person has, as `persona.preview` takes a new persona. A kept version
/// previews the same way, by what the person has of it. `Err` names each
/// part that isn't known.
pub fn flat_draft(
    draft: &Draft,
    lists: &Lists,
    options: &Options,
    instructions: &Instructions,
) -> Result<FlatDraft, Vec<Unknown>> {
    let mut unknown = Vec::new();
    let mut note = |part: Unknown| unknown.push(part);
    let slug = draft.slug();
    if slug.is_none() {
        note(Unknown::Name);
    }
    let title = draft.text(Field::Title);
    if title.is_none() {
        note(Unknown::Title);
    }
    let summary = draft.text(Field::Summary);
    if summary.is_none() {
        note(Unknown::Summary);
    }
    let builds_on = draft.builds_on();
    if builds_on.is_none() {
        note(Unknown::BuildsOn);
    }
    let parts = (lists.capabilities(), lists.skills(), lists.flows());
    if !lists.known() {
        note(Unknown::Lists);
    }
    let own = options.own();
    if own.is_none() {
        note(Unknown::Options);
    }
    let prompt = instructions.text();
    if prompt.is_none() {
        note(Unknown::Instructions);
    }
    match (slug, title, summary, builds_on, parts, own, prompt) {
        (
            Some(slug),
            Some(title),
            Some(summary),
            Some(builds_on),
            (Some(capabilities), Some(skills), Some(flows)),
            Some(own),
            Some(prompt),
        ) => Ok(FlatDraft {
            capabilities: capabilities.to_vec(),
            extends: builds_on.cloned(),
            flows: flows.to_vec(),
            options: own.to_vec(),
            prompt: prompt.to_owned(),
            skills: skills.to_vec(),
            slug,
            summary: summary.to_owned(),
            title: title.to_owned(),
        }),
        _ => Err(unknown),
    }
}

/// A new preview asks for this computer's default setup. Once it arrives,
/// use that exact sample for both sides, even if the default changes.
pub fn inputs(
    draft: FlatDraft,
    selection: Option<&InstalledSelection>,
    setup: Option<&Setup>,
) -> Result<PreviewInputs, Blocked> {
    Ok(PreviewInputs {
        draft: PreviewDraft::Flat(FlatPreview::new(draft, selection)?),
        source: setup.map_or(Source::Default(Target::Head), Setup::source),
        option_values: None,
    })
}

// --- What it renders against -------------------------------------------------------

/// A fixed setup for pictures and tests only. A live opening never draws
/// these values or sends them in place of a missing answer.
const SCENE_SAMPLE: &str = r#"{
  "config": {
    "athena": {"enabled": false},
    "board": {"enabled": true},
    "status_line": {"gh": false},
    "substrates": {"default": "opencode2", "workloads": {}},
    "tools": {"mode": "work"}
  },
  "harness": {
    "capabilities": {"enqueue_native": true, "steer_native": false},
    "id": "opencode2"
  },
  "mcp": {},
  "model": {"id": "gpt-6.2-sol", "provider": "openai", "variant": "xhigh"},
  "tools": {"web_search": true}
}"#;

pub fn scene_sample() -> SampleContext {
    let value: Value = serde_json::from_str(SCENE_SAMPLE).expect("the scene sample is JSON");
    SampleContext::new(value).expect("the scene sample is an object")
}

/// One of the sample setup's settings Preview settings shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Provider,
    Model,
    Effort,
    Harness,
}

impl Setting {
    pub const ALL: [Setting; 4] = [
        Setting::Provider,
        Setting::Model,
        Setting::Effort,
        Setting::Harness,
    ];

    pub fn words(self) -> &'static str {
        match self {
            Setting::Provider => "Provider",
            Setting::Model => "Model",
            Setting::Effort => "Effort",
            Setting::Harness => "Harness",
        }
    }

    /// Where the setting is held in a sample context: the model's
    /// provider, id and variant, and the harness's id.
    fn path(self) -> (&'static str, &'static str) {
        match self {
            Setting::Provider => ("model", "provider"),
            Setting::Model => ("model", "id"),
            Setting::Effort => ("model", "variant"),
            Setting::Harness => ("harness", "id"),
        }
    }
}

/// What `sample` holds for `setting`, when it holds text there.
pub fn setting(sample: &SampleContext, setting: Setting) -> Option<&str> {
    let (group, key) = setting.path();
    sample.members().get(group)?.get(key)?.as_str()
}

/// `sample` with `setting` set to `value`, every other member as it was.
pub fn with_setting(sample: &SampleContext, setting: Setting, value: &str) -> SampleContext {
    let (group, key) = setting.path();
    let mut members = sample.members().clone();
    let held = members
        .entry(group)
        .or_insert_with(|| Value::Object(Default::default()));
    if !held.is_object() {
        *held = Value::Object(Default::default());
    }
    if let Value::Object(group) = held {
        group.insert(key.to_owned(), Value::String(value.to_owned()));
    }
    SampleContext::new(Value::Object(members)).expect("a sample context stays an object")
}

/// What a setting's picker offers: what `sample` holds first, then each of
/// `known` (what the app knows the person's Fonsos use), once each, in the
/// order given. Nothing empty is offered.
pub fn setting_choices(
    sample: &SampleContext,
    which: Setting,
    known: impl IntoIterator<Item = String>,
) -> Vec<String> {
    let mut choices: Vec<String> = setting(sample, which)
        .map(str::to_owned)
        .into_iter()
        .collect();
    for value in known {
        if !value.is_empty() && !choices.contains(&value) {
            choices.push(value);
        }
    }
    choices
}

/// Whose values a preview renders with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Against {
    /// The sample setup the person set.
    Sample,
    /// A named Fonso's own setup as it is now: read, never changed.
    Fonso { id: AgentId, name: String },
}

/// What a preview renders against: the sample setup, and whether a named
/// Fonso's own setup stands in for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub sample: SampleContext,
    pub against: Against,
}

impl Setup {
    pub fn from_sample(sample: SampleContext) -> Self {
        Self {
            sample,
            against: Against::Sample,
        }
    }

    /// The source a request names: the sample for a head Fonso, or the
    /// named Fonso.
    pub fn source(&self) -> Source {
        match &self.against {
            Against::Sample => Source::Sample {
                context: self.sample.clone(),
                target: Target::Head,
            },
            Against::Fonso { id, .. } => Source::Agent(id.clone()),
        }
    }

    /// What "Use values from" shows.
    pub fn against_words(&self) -> &str {
        match &self.against {
            Against::Sample => SAMPLE_SETUP,
            Against::Fonso { name, .. } => name,
        }
    }

    /// Whether a pair may be asked for: never against a named Fonso.
    pub fn compares(&self) -> bool {
        self.against == Against::Sample
    }
}

// --- What a comparison sets side by side ------------------------------------------

/// The one thing a pair differs in: one of the persona's own options, or
/// whether one tool is available.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    Option { id: String, title: String },
    Tool { key: String },
}

impl Subject {
    /// The Compare picker's words: the option's title, or "Tool · Web
    /// search".
    pub fn words(&self) -> String {
        match self {
            Subject::Option { title, .. } => title.clone(),
            Subject::Tool { key } => format!("{TOOL} \u{b7} {}", super::vocabulary::key_words(key)),
        }
    }
}

/// What the Compare picker offers: each of the persona's own options with
/// two choices or more, then each tool the sample setup or the last
/// preview's context keys name as one that is there or not, once each.
pub fn subjects(
    own: &[OptionDef],
    keys: Option<&ContextKeys>,
    sample: &SampleContext,
) -> Vec<Subject> {
    let mut subjects: Vec<Subject> = own
        .iter()
        .filter(|option| option.values.len() >= 2)
        .map(|option| Subject::Option {
            id: option.id.clone(),
            title: option.title.clone(),
        })
        .collect();
    let mut tools: Vec<String> = Vec::new();
    if let Some(Value::Object(held)) = sample.members().get("tools") {
        tools.extend(held.keys().cloned());
    }
    if let Some(served) = keys.and_then(|keys| keys.0.get("tools")) {
        tools.extend(
            served
                .0
                .iter()
                .filter(|(_, kind)| *kind == "boolean")
                .map(|(key, _)| key.clone()),
        );
    }
    tools.sort();
    tools.dedup();
    // A tool can be compared only where the sample has a `tools` object to
    // set it in.
    if matches!(sample.members().get("tools"), Some(Value::Object(_))) {
        subjects.extend(tools.into_iter().map(|key| Subject::Tool { key }));
    }
    subjects
}

/// A pair as the person set it: the one thing it compares, and each
/// side's value (an option's choice id; a tool's sides are fixed).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pair {
    subject: Subject,
    left: Option<String>,
    right: Option<String>,
}

/// One value a side picker offers: the value sent (an option's choice id)
/// and its words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideChoice {
    pub value: Option<String>,
    pub words: String,
}

impl Pair {
    /// The pair `subject` starts as: an option's default on the left and
    /// its first other choice on the right; a tool unavailable on the left
    /// and available on the right. `None` for an option `own` doesn't hold
    /// with two choices.
    pub fn first(subject: Subject, own: &[OptionDef]) -> Option<Self> {
        let (left, right) = match &subject {
            Subject::Option { id, .. } => {
                let option = own.iter().find(|option| &option.id == id)?;
                let other = option
                    .values
                    .iter()
                    .find(|value| value.id != option.default)?;
                (Some(option.default.clone()), Some(other.id.clone()))
            }
            Subject::Tool { .. } => (None, None),
        };
        Some(Self {
            subject,
            left,
            right,
        })
    }

    pub fn subject(&self) -> &Subject {
        &self.subject
    }

    /// What `side`'s picker offers. A tool's sides are fixed, as the core
    /// comparison sets the tool unavailable on the left and available on
    /// the right.
    pub fn choices(&self, side: Side, own: &[OptionDef]) -> Vec<SideChoice> {
        match &self.subject {
            Subject::Option { id, .. } => own
                .iter()
                .find(|option| &option.id == id)
                .map(|option| {
                    option
                        .values
                        .iter()
                        .map(|value| SideChoice {
                            value: Some(value.id.clone()),
                            words: value.title.clone(),
                        })
                        .collect()
                })
                .unwrap_or_default(),
            Subject::Tool { .. } => vec![SideChoice {
                value: None,
                words: match side {
                    Side::Left => UNAVAILABLE,
                    Side::Right => AVAILABLE,
                }
                .into(),
            }],
        }
    }

    /// The value `side` holds.
    pub fn value(&self, side: Side) -> Option<&str> {
        match side {
            Side::Left => self.left.as_deref(),
            Side::Right => self.right.as_deref(),
        }
    }

    /// What `side`'s picker shows.
    pub fn words(&self, side: Side, own: &[OptionDef]) -> String {
        let held = self.value(side);
        self.choices(side, own)
            .into_iter()
            .find(|choice| choice.value.as_deref() == held)
            .map(|choice| choice.words)
            .unwrap_or_else(|| held.unwrap_or_default().to_owned())
    }

    /// Sets `side` to `value` when it is one `side` offers. Picking what the
    /// other side holds swaps the two, so the sides never hold the same
    /// value. Returns whether the pair changed.
    pub fn pick(&mut self, side: Side, value: Option<String>, own: &[OptionDef]) -> bool {
        if !self
            .choices(side, own)
            .iter()
            .any(|choice| choice.value == value)
        {
            return false;
        }
        let (held, other) = match side {
            Side::Left => (&mut self.left, &mut self.right),
            Side::Right => (&mut self.right, &mut self.left),
        };
        if *held == value {
            return false;
        }
        if *other == value {
            *other = held.take();
        }
        *held = value;
        true
    }

    /// The core comparison of the pair. Both sides holding the same value
    /// is a pair core refuses as unchanged.
    pub fn dimension(&self) -> Dimension {
        match &self.subject {
            Subject::Option { id, .. } => Dimension::Option {
                id: id.clone(),
                left: self.left.clone(),
                right: self.right.clone(),
            },
            Subject::Tool { key } => Dimension::Tool { key: key.clone() },
        }
    }
}

/// The lines of `ours` that `theirs` doesn't have, as byte ranges of
/// `ours` without their line ends: what a pair marks as the difference on
/// that side. Lines are matched in order, as the longest run of lines the
/// two share; a blank line is never marked.
pub fn lines_only_in(ours: &str, theirs: &str) -> Vec<Range<usize>> {
    let mine = line_ranges(ours);
    let other: Vec<&str> = line_ranges(theirs)
        .into_iter()
        .map(|range| &theirs[range])
        .collect();
    let line = |at: usize| &ours[mine[at].clone()];
    // The longest common run of lines, by the usual table from the end.
    let (n, m) = (mine.len(), other.len());
    let mut table = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            table[i][j] = if line(i) == other[j] {
                table[i + 1][j + 1] + 1
            } else {
                table[i + 1][j].max(table[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut marked = Vec::new();
    while i < n {
        if j < m && line(i) == other[j] {
            i += 1;
            j += 1;
        } else if j < m && table[i][j + 1] > table[i + 1][j] {
            j += 1;
        } else {
            if !line(i).trim().is_empty() {
                marked.push(mine[i].clone());
            }
            i += 1;
        }
    }
    marked
}

/// Each line of `text` as a byte range, without its line end.
fn line_ranges(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    for (at, c) in text.char_indices() {
        if c == '\n' {
            let end = if text[..at].ends_with('\r') {
                at - 1
            } else {
                at
            };
            ranges.push(start..end);
            start = at + 1;
        }
    }
    ranges.push(start..text.len());
    ranges
}

// --- A template problem -------------------------------------------------------------

/// One problem with the instructions, as Check the instructions shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// What is wrong, in a sentence.
    pub said: String,
    /// What to do about it.
    pub help: &'static str,
    /// The line of the instructions it is on, counted from 1, and that
    /// line's text; `None` when the service gave it no place.
    pub line: Option<(u32, String)>,
}

/// The problem to show of `diagnostics`, reported for the instructions
/// `template`: the first with a place in it, else the first. An option the
/// persona doesn't declare is named from the template where the service
/// points; any other problem says what the service said.
pub fn problem(diagnostics: &[Diagnostic], template: &str) -> Option<Problem> {
    let diagnostic = diagnostics
        .iter()
        .find(|diagnostic| diagnostic.line.is_some())
        .or_else(|| diagnostics.first())?;
    let line = diagnostic.line.and_then(|line| {
        let text = template
            .lines()
            .nth(usize::try_from(line).ok()?.checked_sub(1)?)?;
        Some((line, text.to_owned()))
    });
    let named = match (diagnostic.kind.as_str(), &line, diagnostic.column) {
        ("undeclared_option", Some((_, text)), Some(column)) => option_at(text, column),
        _ => None,
    };
    Some(match named {
        Some(id) => Problem {
            said: undeclared_words(&id),
            help: CHECK_OPTION,
            line,
        },
        None => Problem {
            said: diagnostic.message.clone(),
            help: UNCHANGED,
            line,
        },
    })
}

/// The option id a reference to `options` names at `column` of `line`
/// (counted in characters from 1): `ghost` of `options.ghost` or
/// `options["ghost"]`. `None` when no such reference starts there.
fn option_at(line: &str, column: u32) -> Option<String> {
    let start = line
        .char_indices()
        .nth(usize::try_from(column).ok()?.checked_sub(1)?)
        .map(|(at, _)| at)?;
    let rest = line[start..].strip_prefix("options")?;
    let id: String = if let Some(dotted) = rest.strip_prefix('.') {
        dotted
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect()
    } else {
        let bracket = rest.strip_prefix('[')?;
        let quote = bracket.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let inner = &bracket[1..];
        inner[..inner.find(quote)?].to_owned()
    };
    (!id.is_empty()).then_some(id)
}

/// The byte where line `line` (counted from 1) of `text` starts: where
/// Back to line puts the caret.
pub fn line_start(text: &str, line: u32) -> Option<usize> {
    let skip = usize::try_from(line).ok()?.checked_sub(1)?;
    if skip == 0 {
        return Some(0);
    }
    text.match_indices('\n').nth(skip - 1).map(|(at, _)| at + 1)
}
