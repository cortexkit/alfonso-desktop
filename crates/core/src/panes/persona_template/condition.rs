//! The persona editor's Instructions tab and its Insert condition dialog,
//! by rules that hold without a window.
//!
//! The instructions are one template the person edits as text
//! ([`Instructions`]). Insert condition takes the text selected in it and
//! wraps it in ordinary template text that includes it only for one
//! choice of one of the author's options:
//!
//! ```text
//! {% if options.length == "detailed" %}
//! Include an example for each finding.
//! {% endif %}
//! ```
//!
//! The person picks the option and the choice by their titles
//! ([`Condition`]); the ids the template reads come from the option's
//! definition, so no template syntax is typed. What Insert writes is plain
//! text in the template, which the person can go on editing like any
//! other: nothing here keeps a second copy of the condition.
//!
//! What may change depends on how the editor opened, as for the persona's
//! options (`options`): a new persona starts with empty instructions; a
//! copy is saved as its source plus a new title and name, so its
//! instructions are the source's, not known here and never changed; an
//! edit's instructions come from the read of the version it edits
//! ([`Instructions::load`]).

use std::ops::Range;

use super::options::{Options, valid_id};
use crate::panes::persona_editor::Start;
use crate::wire::persona_authoring::{Choice, OptionDef};

// --- Words ----------------------------------------------------------------------

/// The question over the instructions.
pub const HEADING: &str = "What should this persona do?";
/// What a screen reader calls the instructions' text field.
pub const INSTRUCTIONS: &str = "Instructions";
/// The buttons beside the heading and under the text field.
pub const INSERT_VALUE: &str = "Insert value\u{2026}";
pub const INSERT_CONDITION: &str = "Insert condition\u{2026}";
pub const PREVIEW: &str = "Preview\u{2026}";
pub const TEMPLATE_INPUTS: &str = "Template inputs\u{2026}";
/// The note under the text field.
pub const PUBLIC_NOTE: &str = "Anyone can read these instructions if you publish this persona.";
/// The titles of the dialogs the buttons open.
pub const INSERT_VALUE_TITLE: &str = "Insert value";
pub const TEMPLATE_INPUTS_TITLE: &str = "Template inputs";
pub const CONDITION_TITLE: &str = "Insert condition";
/// The Insert condition dialog: the line over the pickers, the word
/// between them, what a screen reader calls each picker, the button for
/// another condition, and the foot's buttons.
pub const INCLUDE_WHEN: &str = "Include this sentence only when:";
pub const IS: &str = "is";
pub const OPTION: &str = "Option";
pub const CHOICE: &str = "Choice";
pub const ADD_CONDITION: &str = "Add condition";
pub const INSERT: &str = "Insert";
pub const CANCEL: &str = "Cancel";

/// The title of the preview of the persona titled `title`: "Preview
/// Reviewer’s instructions", or "Preview the instructions" while the
/// persona has no title.
pub fn preview_title(title: &str) -> String {
    let title = title.trim();
    if title.is_empty() {
        "Preview the instructions".into()
    } else {
        format!("Preview {title}\u{2019}s instructions")
    }
}

/// The title of the persona an opening on `start` edits or copies, as the
/// way in names it; `None` for a new persona, which has none yet.
pub fn persona_title(start: &Start) -> Option<&str> {
    match start {
        Start::New => None,
        Start::ForkCatalog { title, .. }
        | Start::ForkPrivate { title, .. }
        | Start::Edit { title, .. } => Some(title),
    }
}

/// The sentence saying which choices leave the selected text out: "For
/// Brief, the instructions will skip this sentence.", naming every other
/// choice ("For Brief and Short, …", "For A, B and C, …"). `None` when no
/// other choice is given.
pub fn skipped_words(others: &[&str]) -> Option<String> {
    let (last, rest) = others.split_last()?;
    let named = if rest.is_empty() {
        (*last).to_owned()
    } else {
        format!("{} and {last}", rest.join(", "))
    };
    Some(format!(
        "For {named}, the instructions will skip this sentence."
    ))
}

// --- The instructions -----------------------------------------------------------

/// The instructions of one opening's draft: the template as the person has
/// it now, and whether they may change it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instructions {
    /// The template's text; `None` when not known.
    text: Option<String>,
    /// The count of changes made since the editor opened.
    revision: u64,
}

impl Instructions {
    /// The instructions an opening on `start` begins with: empty for a new
    /// persona, not known for a copy or an edit before its read.
    pub fn new(start: &Start) -> Self {
        Self {
            text: (*start == Start::New).then(String::new),
            revision: 0,
        }
    }

    /// Takes the instructions, the prompt read of the version edited, or of
    /// a copy's source. Only instructions that aren't known yet are taken;
    /// returns whether they were.
    pub fn load(&mut self, prompt: &str) -> bool {
        if self.text.is_some() {
            return false;
        }
        self.text = Some(prompt.to_owned());
        true
    }

    /// The template's text, when known.
    pub fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    pub fn known(&self) -> bool {
        self.text.is_some()
    }

    /// Whether the person may change the instructions now.
    pub fn editable(&self) -> bool {
        self.known()
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Takes `text` as the template, when the person may change it and it
    /// differs from what is held. Returns whether it changed.
    pub fn set_text(&mut self, text: &str) -> bool {
        if !self.editable() || self.text.as_deref() == Some(text) {
            return false;
        }
        self.text = Some(text.to_owned());
        self.revision += 1;
        true
    }
}

// --- Template text --------------------------------------------------------------

/// The template text that ends a condition.
pub const END_IF: &str = "{% endif %}";

/// `words` as a quoted template string: a backslash and a double quote
/// are escaped, so any id reads back as itself.
fn quoted(words: &str) -> String {
    let escaped = words.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// How the template reads option `id`: `options.length`, or for an id
/// that doesn't read as one name, `options["my id"]`.
fn option_path(id: &str) -> String {
    if valid_id(id) {
        format!("options.{id}")
    } else {
        format!("options[{}]", quoted(id))
    }
}

/// The template text that opens a condition on option `option` having
/// choice `choice`: `{% if options.length == "detailed" %}`.
pub fn if_tag(option: &str, choice: &str) -> String {
    format!("{{% if {} == {} %}}", option_path(option), quoted(choice))
}

/// Where Insert put its text: the whole of it, and the text it wraps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inserted {
    pub whole: Range<usize>,
    pub body: Range<usize>,
}

/// `text` with the bytes `range` wrapped in a condition on option `option`
/// having choice `choice`, and where the wrapping went.
///
/// When the range covers whole lines (it starts a line and ends one), the
/// opening and closing tags each take a line of their own around it. An
/// empty range on an empty line becomes an
/// empty block with a line inside for the person to write in. Inside a
/// line the tags go round the text on the same line, so the lines around
/// it read as before. A selection that ends with its line's line break
/// leaves the line break after the closing tag.
///
/// `range` must lie on character boundaries of `text`.
pub fn wrap(text: &str, range: Range<usize>, option: &str, choice: &str) -> (String, Inserted) {
    super::vocabulary::wrap_in(text, range, &if_tag(option, choice))
}

/// The byte ranges of `text` that are template tags rather than words:
/// each `{% … %}`, `{{ … }}` and `{# … #}`, so the editor can colour them
/// apart from the instructions they hold. A tag left open isn't one yet
/// and isn't marked.
pub fn tags(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(offset) = text[at..].find('{') {
        let start = at + offset;
        let close = match text.as_bytes().get(start + 1) {
            Some(b'%') => "%}",
            Some(b'{') => "}}",
            Some(b'#') => "#}",
            _ => {
                at = start + 1;
                continue;
            }
        };
        match text[start + 2..].find(close) {
            Some(length) => {
                let end = start + 2 + length + close.len();
                found.push(start..end);
                at = end;
            }
            None => break,
        }
    }
    found
}

// --- Insert condition -----------------------------------------------------------

/// Why Insert changed nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The instructions can't change, or aren't known.
    NotEditable,
    /// The instructions changed since the dialog took its selection.
    Moved,
    /// The picked option or choice is no longer defined.
    Gone,
}

/// The Insert condition dialog's form: the selection it wraps, taken from
/// the instructions at one revision, and the option and choice picked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Condition {
    /// The instructions' revision when the selection was taken. Insert
    /// acts only while the instructions are still at it.
    revision: u64,
    range: Range<usize>,
    selected: String,
    /// The picked option's id and its picked choice's id.
    option: String,
    choice: String,
}

/// The persona's own options a condition may test: those with a choice.
fn offered(options: &Options) -> impl Iterator<Item = &OptionDef> {
    options
        .own()
        .unwrap_or_default()
        .iter()
        .filter(|option| !option.values.is_empty())
}

/// The choice a condition on `option` starts on: the first that isn't the
/// default, since text kept for the default alone rarely needs a
/// condition, or the only one.
fn first_choice(option: &OptionDef) -> Option<&Choice> {
    option
        .values
        .iter()
        .find(|choice| choice.id != option.default)
        .or_else(|| option.values.first())
}

impl Condition {
    /// The form for wrapping the bytes `selection` of the instructions, in
    /// either order, on the first of the persona's own options with a
    /// choice. `None` when the instructions can't change, the selection
    /// doesn't lie in them on character boundaries, or the persona has no
    /// option to test.
    pub fn new(
        instructions: &Instructions,
        options: &Options,
        selection: Range<usize>,
    ) -> Option<Self> {
        if !instructions.editable() {
            return None;
        }
        let text = instructions.text()?;
        let range = selection.start.min(selection.end)..selection.start.max(selection.end);
        let selected = text.get(range.clone())?.to_owned();
        let option = offered(options).next()?;
        let choice = first_choice(option)?;
        Some(Self {
            revision: instructions.revision(),
            range,
            selected,
            option: option.id.clone(),
            choice: choice.id.clone(),
        })
    }

    /// The selected text, as it stood when the dialog opened.
    pub fn selected(&self) -> &str {
        &self.selected
    }

    pub fn option(&self) -> &str {
        &self.option
    }

    pub fn choice(&self) -> &str {
        &self.choice
    }

    /// The options the option picker offers.
    pub fn options<'a>(&self, options: &'a Options) -> Vec<&'a OptionDef> {
        offered(options).collect()
    }

    /// The choices the choice picker offers: the picked option's.
    pub fn choices<'a>(&self, options: &'a Options) -> &'a [Choice] {
        offered(options)
            .find(|option| option.id == self.option)
            .map_or(&[], |option| option.values.as_slice())
    }

    /// The picked option's title and its picked choice's title, when both
    /// are still defined.
    pub fn titles<'a>(&self, options: &'a Options) -> Option<(&'a str, &'a str)> {
        let option = offered(options).find(|option| option.id == self.option)?;
        let choice = option
            .values
            .iter()
            .find(|choice| choice.id == self.choice)?;
        Some((option.title.as_str(), choice.title.as_str()))
    }

    /// Picks option `id`, and its first choice that isn't the default.
    /// Returns whether the form changed.
    pub fn pick_option(&mut self, options: &Options, id: &str) -> bool {
        if self.option == id {
            return false;
        }
        let Some(option) = offered(options).find(|option| option.id == id) else {
            return false;
        };
        let Some(choice) = first_choice(option) else {
            return false;
        };
        self.option = option.id.clone();
        self.choice = choice.id.clone();
        true
    }

    /// Picks choice `id` of the picked option. Returns whether the form
    /// changed.
    pub fn pick_choice(&mut self, options: &Options, id: &str) -> bool {
        if self.choice == id || !self.choices(options).iter().any(|choice| choice.id == id) {
            return false;
        }
        self.choice = id.to_owned();
        true
    }

    /// The sentence saying which choices skip the selected text; `None`
    /// with nothing selected, or no other choice.
    pub fn skipped(&self, options: &Options) -> Option<String> {
        if self.selected.trim().is_empty() {
            return None;
        }
        let others: Vec<&str> = self
            .choices(options)
            .iter()
            .filter(|choice| choice.id != self.choice)
            .map(|choice| choice.title.as_str())
            .collect();
        skipped_words(&others)
    }

    /// Wraps the selection in `instructions` in the picked condition, when
    /// the instructions may change and haven't since the selection was
    /// taken, and the picked option and choice are still defined.
    pub fn insert(
        &self,
        instructions: &mut Instructions,
        options: &Options,
    ) -> Result<Inserted, Refused> {
        if !instructions.editable() {
            return Err(Refused::NotEditable);
        }
        if instructions.revision() != self.revision {
            return Err(Refused::Moved);
        }
        if self.titles(options).is_none() {
            return Err(Refused::Gone);
        }
        let text = instructions.text().ok_or(Refused::NotEditable)?;
        if text.get(self.range.clone()) != Some(self.selected.as_str()) {
            return Err(Refused::Moved);
        }
        let (wrapped, inserted) = wrap(text, self.range.clone(), &self.option, &self.choice);
        instructions.set_text(&wrapped);
        Ok(inserted)
    }
}
