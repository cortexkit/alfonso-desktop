//! The options a persona's author defines, as the editor's Options tab and
//! its Add option dialog show and change them, by rules that hold without
//! a window.
//!
//! An option is something a person choosing the persona for a Fonso picks
//! from: its title, its id, its choices (each with a title and an id) and
//! the choice taken when nothing is picked. The instructions read the
//! picked choice's id as `options.<id>`; the person reads titles only.
//! The author defines every option and its choices: nothing is ever added
//! on the author's behalf, not even a choice of how the persona replies.
//!
//! What may change depends on how the editor opened, as for the persona's
//! lists (`persona_editor::lists`):
//!
//! - A new persona starts with no options and may add any.
//! - A copy's options come from the read of its source, and an edit's from
//!   the read of the version it edits ([`Options::load`]); until then they
//!   show as not known.
//!
//! The rules `persona_authoring::options` checks before a save hold here
//! too, so a change made here never builds a write those checks refuse:
//! no option is removed or moved, an option's id never changes once it is
//! kept, and a choice that names a tool (the service's `message_tool`)
//! keeps its id and stays.
//!
//! Two things come from the service as plain inputs the caller hands over:
//! the options a base gives ([`Inherited`], from a `persona.preview`'s
//! compiled options), shown apart and never changed here; and which
//! options the instructions use ([`Usage`], from a rendered preview's
//! `referenced` and `unreferenced` ids). Until a preview says, whether an
//! option is used is not known, and nothing is marked.

use std::collections::BTreeSet;

use crate::panes::persona_editor::{FONSO_BASE, FONSO_BASE_PACKAGE, Start};
use crate::wire::persona_authoring::preview::{CompiledOptions, Origin, Outcome};
use crate::wire::persona_authoring::{Base, Body, Choice, OptionDef};

// --- Words ----------------------------------------------------------------------

/// The heading of the Options tab.
pub const HEADING: &str = "Options";
/// The button beside the heading, and the dialog it opens with its main
/// button.
pub const ADD_OPTION: &str = "Add option\u{2026}";
pub const ADD_OPTION_TITLE: &str = "Add option";
/// The button beside one of the author's options, the dialog it opens and
/// that dialog's main button.
pub const EDIT: &str = "Edit\u{2026}";
pub const EDIT_OPTION_TITLE: &str = "Edit option";
pub const DONE: &str = "Done";
pub const CANCEL: &str = "Cancel";
/// What the tab says when the persona has no options at all.
pub const NO_OPTIONS: &str = "No options yet";
pub const NO_OPTIONS_HELP: [&str; 2] = [
    "Add an option to let people choose how this persona works.",
    "Then use Insert condition in Instructions to apply that choice.",
];
/// The mark under an option the instructions don't read, what to do about
/// it and the button that does it.
pub const NOT_USED: &str = "Not used in instructions";
pub const NOT_USED_HELP: &str =
    "Choose a sentence in Instructions, then use Insert condition to connect it to this option.";
pub const GO_TO_INSTRUCTIONS: &str = "Go to Instructions";
/// The Add option dialog's labels.
pub const TITLE: &str = "Title";
pub const ID: &str = "ID";
pub const CHOICES: &str = "Choices";
pub const ADD_CHOICE: &str = "Add choice";
pub const DEFAULT: &str = "Default";
pub const IDS_NOTE: &str = "Insert condition uses these IDs. You can choose by title.";
/// What a screen reader says of a choice's fields and its remove button,
/// before the choice's number.
pub const CHOICE: &str = "Choice";
pub const REMOVE: &str = "Remove";
/// Between choices in a row.
const BETWEEN: &str = "  \u{b7}  ";

/// The line under an option naming the choice taken when nothing is
/// picked: "Default: Brief".
pub fn default_words(title: &str) -> String {
    format!("Default: {title}")
}

/// An option's choices on one line: "Brief  ·  Detailed".
pub fn choices_words<'a>(titles: impl IntoIterator<Item = &'a str>) -> String {
    titles.into_iter().collect::<Vec<_>>().join(BETWEEN)
}

// --- Ids -------------------------------------------------------------------------

/// Whether `id` can name an option or a choice: a lowercase letter, then
/// lowercase letters, digits and underscores. The instructions read an
/// option as `options.<id>` and compare it with `"<choice id>"`, so an id
/// must read as one name there, and two ids never differ only in case.
pub fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    chars.next().is_some_and(|first| first.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

// --- The Add option form -------------------------------------------------------------

/// One choice as the form holds it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ChoiceForm {
    pub title: String,
    pub id: String,
    /// The tool a kept choice names, kept exactly as the service set it.
    /// Such a choice keeps its id and can't be removed.
    message_tool: Option<String>,
}

impl ChoiceForm {
    /// Whether the person may change this choice's id or remove it: not
    /// when it names a tool, which only the service sets.
    pub fn fixed(&self) -> bool {
        self.message_tool.is_some()
    }
}

/// Why the form can't be added yet. Nothing changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Problem {
    NoTitle,
    NoId,
    /// The id isn't one [`valid_id`] allows.
    BadId,
    /// Another option, the persona's own or a base's, has this id.
    IdTaken,
    /// An option offers at least two choices.
    TooFewChoices,
    ChoiceUntitled,
    ChoiceNoId,
    BadChoiceId,
    /// Two choices have the same id.
    ChoiceIdTwice,
    /// The option being changed is gone, or the options can't change.
    Gone,
}

impl Problem {
    /// The sentence the dialog shows for a problem the person can't see by
    /// looking at the form. An empty field shows nothing: the main button
    /// waits until it is filled.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Problem::BadId | Problem::BadChoiceId => Some(
                "An ID starts with a lowercase letter and uses only lowercase letters, digits and underscores.",
            ),
            Problem::IdTaken => Some("Another option already uses this ID."),
            Problem::ChoiceIdTwice => Some("Each choice needs its own ID."),
            Problem::NoTitle
            | Problem::NoId
            | Problem::TooFewChoices
            | Problem::ChoiceUntitled
            | Problem::ChoiceNoId
            | Problem::Gone => None,
        }
    }
}

/// The Add option dialog's form: a new option, or one of the persona's own
/// options being changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    /// The id of the option being changed; `None` for a new one.
    editing: Option<String>,
    title: String,
    id: String,
    choices: Vec<ChoiceForm>,
    /// Which choice is the default, by its place among the choices.
    default: Option<usize>,
}

impl Default for Form {
    fn default() -> Self {
        Self::new()
    }
}

impl Form {
    /// A new option: no title or id, two empty choices, the first of them
    /// the default.
    pub fn new() -> Self {
        Self {
            editing: None,
            title: String::new(),
            id: String::new(),
            choices: vec![ChoiceForm::default(), ChoiceForm::default()],
            default: Some(0),
        }
    }

    /// The form of `option`, one of the persona's own, to change it.
    pub fn of(option: &OptionDef) -> Self {
        let choices: Vec<ChoiceForm> = option
            .values
            .iter()
            .map(|choice| ChoiceForm {
                title: choice.title.clone(),
                id: choice.id.clone(),
                message_tool: choice.message_tool.clone(),
            })
            .collect();
        let default = choices
            .iter()
            .position(|choice| choice.id == option.default);
        Self {
            editing: Some(option.id.clone()),
            title: option.title.clone(),
            id: option.id.clone(),
            choices,
            default,
        }
    }

    /// The id of the option being changed; `None` for a new one.
    pub fn editing(&self) -> Option<&str> {
        self.editing.as_deref()
    }

    /// Whether the id may be typed: only for a new option. A kept option's
    /// id never changes.
    pub fn id_editable(&self) -> bool {
        self.editing.is_none()
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn choices(&self) -> &[ChoiceForm] {
        &self.choices
    }

    /// Which choice is the default, by its place among the choices.
    pub fn default_choice(&self) -> Option<usize> {
        self.default
    }

    /// Each field's setter returns whether the form changed.
    pub fn set_title(&mut self, title: &str) -> bool {
        set(&mut self.title, title)
    }

    pub fn set_id(&mut self, id: &str) -> bool {
        self.id_editable() && set(&mut self.id, id)
    }

    pub fn set_choice_title(&mut self, at: usize, title: &str) -> bool {
        self.choices
            .get_mut(at)
            .is_some_and(|choice| set(&mut choice.title, title))
    }

    /// Sets choice `at`'s id, unless the choice names a tool.
    pub fn set_choice_id(&mut self, at: usize, id: &str) -> bool {
        self.choices
            .get_mut(at)
            .filter(|choice| !choice.fixed())
            .is_some_and(|choice| set(&mut choice.id, id))
    }

    /// Adds an empty choice at the end and returns its place.
    pub fn add_choice(&mut self) -> usize {
        self.choices.push(ChoiceForm::default());
        self.choices.len() - 1
    }

    /// Whether choice `at` may be removed: not one that names a tool.
    pub fn can_remove(&self, at: usize) -> bool {
        self.choices.get(at).is_some_and(|choice| !choice.fixed())
    }

    /// Removes choice `at`, when it may be. The default stays on the same
    /// choice; when that one goes, the first choice left is the default.
    pub fn remove_choice(&mut self, at: usize) -> bool {
        if !self.can_remove(at) {
            return false;
        }
        self.choices.remove(at);
        self.default = match self.default {
            Some(held) if held == at => (!self.choices.is_empty()).then_some(0),
            Some(held) if held > at => Some(held - 1),
            held => held,
        };
        true
    }

    /// Makes choice `at` the default.
    pub fn set_default(&mut self, at: usize) -> bool {
        if at >= self.choices.len() || self.default == Some(at) {
            return false;
        }
        self.default = Some(at);
        true
    }

    /// The sentence the dialog shows now, for the first problem the person
    /// can't see by looking ([`Problem::words`]), whatever else is still
    /// empty: an ID typed wrong or taken is said as soon as it is typed.
    pub fn said(&self, options: &Options) -> Option<&'static str> {
        let id_problem = if self.id.is_empty() || !self.id_editable() {
            None
        } else if !valid_id(&self.id) {
            Some(Problem::BadId)
        } else if options.taken(&self.id) {
            Some(Problem::IdTaken)
        } else {
            None
        };
        let mut ids = BTreeSet::new();
        let choice_problem = self
            .choices
            .iter()
            .filter(|choice| !choice.id.is_empty())
            .find_map(|choice| {
                if !valid_id(&choice.id) {
                    Some(Problem::BadChoiceId)
                } else if !ids.insert(choice.id.as_str()) {
                    Some(Problem::ChoiceIdTwice)
                } else {
                    None
                }
            });
        id_problem.or(choice_problem).and_then(Problem::words)
    }

    /// The option the form defines, checked against `options`: the
    /// persona's own and its base's. The first problem found, in the
    /// form's order, otherwise.
    pub fn check(&self, options: &Options) -> Result<OptionDef, Problem> {
        if !options.editable() {
            return Err(Problem::Gone);
        }
        if let Some(editing) = &self.editing
            && options.get(editing).is_none()
        {
            return Err(Problem::Gone);
        }
        let title = self.title.trim();
        if title.is_empty() {
            return Err(Problem::NoTitle);
        }
        if self.id.is_empty() {
            return Err(Problem::NoId);
        }
        if !valid_id(&self.id) {
            return Err(Problem::BadId);
        }
        if self.editing.is_none() && options.taken(&self.id) {
            return Err(Problem::IdTaken);
        }
        if self.choices.len() < 2 {
            return Err(Problem::TooFewChoices);
        }
        let mut ids = BTreeSet::new();
        for choice in &self.choices {
            if choice.title.trim().is_empty() {
                return Err(Problem::ChoiceUntitled);
            }
            if choice.id.is_empty() {
                return Err(Problem::ChoiceNoId);
            }
            if !valid_id(&choice.id) {
                return Err(Problem::BadChoiceId);
            }
            if !ids.insert(choice.id.as_str()) {
                return Err(Problem::ChoiceIdTwice);
            }
        }
        let default = self
            .default
            .and_then(|at| self.choices.get(at))
            .ok_or(Problem::TooFewChoices)?;
        Ok(OptionDef {
            default: default.id.clone(),
            id: self.id.clone(),
            title: title.to_owned(),
            values: self
                .choices
                .iter()
                .map(|choice| Choice {
                    id: choice.id.clone(),
                    message_tool: choice.message_tool.clone(),
                    title: choice.title.trim().to_owned(),
                })
                .collect(),
        })
    }
}

fn set(held: &mut String, to: &str) -> bool {
    if held == to {
        return false;
    }
    to.clone_into(held);
    true
}

// --- What the service says ------------------------------------------------------------

/// Whether the instructions read an option.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Used,
    NotUsed,
    /// No preview has said: nothing is marked.
    Unknown,
}

/// Which options a preview of the persona's instructions says they read
/// and which they don't, by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    referenced: BTreeSet<String>,
    unreferenced: BTreeSet<String>,
}

impl Usage {
    pub fn new(
        referenced: impl IntoIterator<Item = String>,
        unreferenced: impl IntoIterator<Item = String>,
    ) -> Self {
        Self {
            referenced: referenced.into_iter().collect(),
            unreferenced: unreferenced.into_iter().collect(),
        }
    }

    /// What a preview's outcome says: a rendered one always says; one
    /// with diagnostics says only when the service worked the ids out.
    pub fn of(outcome: &Outcome) -> Option<Self> {
        match outcome {
            Outcome::Rendered {
                referenced,
                unreferenced,
                ..
            }
            | Outcome::Diagnosed {
                referenced: Some(referenced),
                unreferenced: Some(unreferenced),
                ..
            } => Some(Self::new(referenced.clone(), unreferenced.clone())),
            Outcome::Diagnosed { .. } => None,
        }
    }

    /// Whether option `id` is read. An id the preview names in neither
    /// list, as for an option added since, is not known.
    pub fn of_option(&self, id: &str) -> Use {
        if self.referenced.contains(id) {
            Use::Used
        } else if self.unreferenced.contains(id) {
            Use::NotUsed
        } else {
            Use::Unknown
        }
    }
}

/// One option a base gives, as the Options tab shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseOption {
    pub id: String,
    pub title: String,
    /// The choices' titles, in order.
    pub choices: Vec<String>,
    /// The default choice's title.
    pub default: String,
    /// The persona that declared it; `None` when the service couldn't say.
    pub from: Option<Origin>,
}

/// The options a base gives the persona, and the base they were read for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inherited {
    of: Base,
    options: Vec<BaseOption>,
}

impl Inherited {
    pub fn new(of: Base, options: Vec<BaseOption>) -> Self {
        Self { of, options }
    }

    /// The options a preview of a persona on `of` lists that the persona
    /// doesn't declare itself: every option not named in `own` and not
    /// declared by a private persona (the only private persona a preview
    /// names is the one previewed).
    pub fn from_preview(of: Base, compiled: &CompiledOptions, own: &[OptionDef]) -> Self {
        let options = compiled
            .entries()
            .iter()
            .filter(|entry| !own.iter().any(|option| option.id == entry.id))
            .filter(|entry| !matches!(entry.declared_by, Some(Origin::Private(_))))
            .map(|entry| BaseOption {
                id: entry.id.clone(),
                title: entry.title.clone(),
                choices: entry
                    .values
                    .iter()
                    .map(|choice| choice.title.clone())
                    .collect(),
                default: entry
                    .values
                    .iter()
                    .find(|choice| choice.id == entry.default)
                    .map(|choice| choice.title.clone())
                    .unwrap_or_else(|| entry.default.clone()),
                from: entry.declared_by.clone(),
            })
            .collect();
        Self { of, options }
    }

    pub fn of(&self) -> &Base {
        &self.of
    }

    /// The options, grouped by the persona that declared them, in the
    /// order each group first appears.
    pub fn groups(&self) -> Vec<BaseGroup<'_>> {
        let mut groups: Vec<BaseGroup<'_>> = Vec::new();
        for option in &self.options {
            match groups
                .iter_mut()
                .find(|group| group.from == option.from.as_ref())
            {
                Some(group) => group.options.push(option),
                None => groups.push(BaseGroup {
                    from: option.from.as_ref(),
                    options: vec![option],
                }),
            }
        }
        groups
    }
}

/// The options one base declares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseGroup<'a> {
    from: Option<&'a Origin>,
    pub options: Vec<&'a BaseOption>,
}

impl BaseGroup<'_> {
    /// The base's name as the person reads it.
    fn name(&self) -> Option<&str> {
        match self.from {
            Some(Origin::Catalog(package)) if package.as_str() == FONSO_BASE_PACKAGE => {
                Some(FONSO_BASE)
            }
            Some(Origin::Catalog(package)) => Some(package.as_str()),
            Some(Origin::Private(_)) | None => None,
        }
    }

    /// The caption over the group: "From Fonso base".
    pub fn caption(&self) -> String {
        match self.name() {
            Some(name) => format!("From {name}"),
            None => "From its base".into(),
        }
    }

    /// The sentence under the group.
    pub fn note(&self) -> String {
        match self.name() {
            Some(name) => {
                format!("{name} defines these choices. You can add options of your own.")
            }
            None => "Its base defines these choices. You can add options of your own.".into(),
        }
    }
}

// --- The persona's own options --------------------------------------------------------

/// One of the persona's own options as the tab draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OptionRow {
    pub id: String,
    pub title: String,
    /// The choices' titles on one line.
    pub choices: String,
    /// "Default: <title>".
    pub default: String,
    pub used: Use,
}

/// The options of one opening's draft: the persona's own, which it may
/// change, and what the service says of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The persona's own options; `None` when not known.
    own: Option<Vec<OptionDef>>,
    /// What the persona builds on, as far as the read of an edit or of a
    /// copy's source said.
    loaded_base: Option<Option<Base>>,
    inherited: Option<Inherited>,
    usage: Option<Usage>,
    /// The count of changes made since the editor opened.
    revision: u64,
}

impl Options {
    /// The options an opening on `start` begins with: none for a new
    /// persona, not known for a copy or an edit before its read.
    pub fn new(start: &Start) -> Self {
        Self {
            own: (*start == Start::New).then(Vec::new),
            loaded_base: None,
            inherited: None,
            usage: None,
            revision: 0,
        }
    }

    /// Takes the options, and what the persona builds on, from the body read
    /// of the version edited, or of a copy's source. Only options that aren't
    /// known yet are taken; returns whether they were.
    pub fn load(&mut self, body: &Body) -> bool {
        if self.own.is_some() {
            return false;
        }
        self.own = Some(body.options.clone());
        self.loaded_base = Some(body.extends.clone());
        true
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn known(&self) -> bool {
        self.own.is_some()
    }

    /// Whether the person may add or change options now.
    pub fn editable(&self) -> bool {
        self.known()
    }

    /// The persona's own options as `persona.save` takes them, when known.
    pub fn own(&self) -> Option<&[OptionDef]> {
        self.own.as_deref()
    }

    /// The persona's own option `id`.
    pub fn get(&self, id: &str) -> Option<&OptionDef> {
        self.own.as_ref()?.iter().find(|option| option.id == id)
    }

    /// Hands over the options a base gives, read for the base they name.
    pub fn set_inherited(&mut self, inherited: Option<Inherited>) {
        self.inherited = inherited;
    }

    /// The options the persona's base gives, when they were read for the
    /// base it builds on now. `builds_on` is what the draft says it builds
    /// on, `None` when the draft doesn't know (an edit's read says it
    /// instead); options read for another base, or for a persona with
    /// none, are not shown.
    pub fn inherited(&self, builds_on: Option<Option<&Base>>) -> Option<&Inherited> {
        let base = builds_on.or(self.loaded_base.as_ref().map(Option::as_ref))??;
        self.inherited
            .as_ref()
            .filter(|inherited| inherited.of == *base)
    }

    /// Hands over what the newest preview of the instructions says they
    /// read, or nothing when no preview says.
    pub fn set_usage(&mut self, usage: Option<Usage>) {
        self.usage = usage;
    }

    /// Whether the instructions read option `id`, as far as a preview said.
    pub fn used(&self, id: &str) -> Use {
        self.usage
            .as_ref()
            .map_or(Use::Unknown, |usage| usage.of_option(id))
    }

    /// The persona's own options as the tab draws them; `None` when not
    /// known.
    pub fn rows(&self) -> Option<Vec<OptionRow>> {
        let own = self.own.as_ref()?;
        Some(
            own.iter()
                .map(|option| {
                    let default = option
                        .values
                        .iter()
                        .find(|choice| choice.id == option.default)
                        .map_or(option.default.as_str(), |choice| choice.title.as_str());
                    OptionRow {
                        id: option.id.clone(),
                        title: option.title.clone(),
                        choices: choices_words(
                            option.values.iter().map(|choice| choice.title.as_str()),
                        ),
                        default: default_words(default),
                        used: self.used(&option.id),
                    }
                })
                .collect(),
        )
    }

    /// Whether `id` is taken: by one of the persona's own options or by
    /// one its base gives.
    pub fn taken(&self, id: &str) -> bool {
        self.get(id).is_some()
            || self
                .inherited
                .as_ref()
                .is_some_and(|inherited| inherited.options.iter().any(|option| option.id == id))
    }

    /// Adds the option `form` defines, or changes the one it was opened
    /// for in its place. Returns the option's id, or why nothing changed.
    pub fn apply(&mut self, form: &Form) -> Result<String, Problem> {
        let option = form.check(self)?;
        let own = self.own.as_mut().ok_or(Problem::Gone)?;
        match form.editing() {
            Some(editing) => {
                let held = own
                    .iter_mut()
                    .find(|held| held.id == editing)
                    .ok_or(Problem::Gone)?;
                if *held == option {
                    return Ok(option.id);
                }
                *held = option.clone();
            }
            None => own.push(option.clone()),
        }
        self.revision += 1;
        Ok(option.id)
    }
}
