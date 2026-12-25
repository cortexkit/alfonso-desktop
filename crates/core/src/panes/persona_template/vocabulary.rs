//! Insert value, Insert condition on what a template may read besides the
//! author's options, and the list of template inputs, by rules that hold
//! without a window.
//!
//! What a template may read comes only from `persona.preview`'s reply for
//! the template kind being previewed ([`Served`]): its vocabulary, each
//! entry a path pattern (`model.provider`, `tools.<key>`) with its value
//! type and whether it may be `null` or missing, and the context keys the
//! preview rendered against (the tools, servers and modules by name). The
//! app keeps no list of its own of what may be read: every entry offered
//! here is a served one, and Insert writes the served path into the
//! template, never a sample value.
//!
//! A newer service names each entry and the group it falls in. For an
//! older one, [`fallback`] holds words keyed by served path: it labels
//! what is served and adds nothing, and an entry it has no words for
//! shows its path, in a group named after the path's first part.
//!
//! An entry that may be missing or empty gets a guard, so a missing value
//! leaves out the whole sentence (or only the value) rather than writing
//! nothing or "none" into the instructions:
//!
//! ```text
//! {% if project.root is defined %}
//! Work in {{ project.root }}.
//! {% endif %}
//! ```

use std::ops::Range;

use super::condition::{END_IF, Inserted, Instructions, Refused};
use super::options::Options;
use crate::wire::persona_authoring::preview::{
    ContextKeys, Preview, Target, Vocabulary, VocabularyEntry,
};

// --- Words ----------------------------------------------------------------------

/// The Insert value dialog: the search field's prompt, the heading over
/// what Insert writes, and the sentence under a guarded value.
pub const SEARCH: &str = "Search by name or template path";
pub const WILL_INSERT: &str = "Will insert";
pub const CHECKS_FIRST: &str = "The template checks before using this value.";
/// What the guard picker offers for a value that may be missing.
pub const LEAVE_SENTENCE: &str = "Leave out the whole sentence";
pub const LEAVE_VALUE: &str = "Leave out only this value";
/// Said in place of the inputs while no preview has served them.
pub const NOT_READ: &str = "Template inputs haven't been read yet.";
/// The list of template inputs: the line over it, the note under it and
/// its button.
pub const INPUTS_INTRO: &str =
    "Insert value and Insert condition use the same list. Search by name or path.";
pub const INPUTS_NOTE: &str =
    "The list follows the template type. It does not offer fields reserved for the system.";
pub const DONE: &str = "Done";
/// The Insert condition dialog on served inputs: the line over the rows,
/// how the rows combine, and the note under a tool's row.
pub const INCLUDE_SELECTED_WHEN: &str = "Include the selected text when";
pub const ALL_MATCH: &str = "All match";
pub const ANY_MATCHES: &str = "Any matches";
pub const TOOL_NOTE: &str = "This checks whether the tool is available. It does not add the tool.";
/// What a screen reader calls a row's pickers and its value field, and
/// the button that removes a row.
pub const INPUT: &str = "Input";
pub const TEST: &str = "Test";
pub const NAME: &str = "Name";
pub const VALUE: &str = "Value";
pub const REMOVE: &str = "Remove condition";
/// What a row's test says.
pub const IS: &str = "is";
pub const IS_NOT: &str = "is not";
pub const IS_AVAILABLE: &str = "is available";
pub const IS_NOT_AVAILABLE: &str = "is not available";

/// The words over the guard picker: "If there is no project folder".
pub fn missing_words(title: &str) -> String {
    format!("If there is no {}", lower_first(title))
}

/// The sentence under a value written as it is: "The actual provider is
/// filled in when the persona runs."
pub fn filled_in_words(title: &str) -> String {
    format!(
        "The actual {} is filled in when the persona runs.",
        lower_first(title)
    )
}

/// `words` with its first letter in lower case, unless the first word is
/// an initialism ("ID", "MCP").
fn lower_first(words: &str) -> String {
    let first = words.split_whitespace().next().unwrap_or_default();
    if first.chars().filter(|c| c.is_uppercase()).count() > 1 {
        return words.to_owned();
    }
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// What the type column says of an entry: that it may be missing or
/// empty, or else what kind of value it is.
pub fn type_words(offer: &Offer) -> String {
    if offer.can_be_undefined {
        return "May be missing".into();
    }
    if offer.nullable {
        return "May be empty".into();
    }
    match offer.value_type.as_str() {
        "string" => "Text".into(),
        "number" => "Number".into(),
        "boolean" => "Yes or no".into(),
        "list" => "List".into(),
        other => other.to_owned(),
    }
}

/// A served key as words: `web_search` reads "Web search".
pub fn key_words(key: &str) -> String {
    let spaced = key.replace(['_', '-'], " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

// --- What a preview served --------------------------------------------------------

/// What one `persona.preview` reply served for the template kind it
/// previewed: the vocabulary and the context keys it rendered against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Served {
    target: Target,
    vocabulary: Vocabulary,
    context_keys: ContextKeys,
}

/// One group of inputs, as served or, from an older service, as the
/// fallback words name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub title: String,
    /// What the group holds, in a sentence; `None` when neither the
    /// service nor the fallback words say.
    pub summary: Option<String>,
}

/// One value a template may read, as Insert value offers it: a served
/// entry, with a placeholder in its path filled in with a served key or
/// one of the author's options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// The path as the template writes it: `model.provider`,
    /// `mcp["linear-team"]`.
    pub path: String,
    pub title: String,
    /// The id of the group it falls in.
    pub group: String,
    /// The served pattern it was made from, and the key that filled its
    /// placeholder, when it had one.
    pub pattern: String,
    pub key: Option<String>,
    pub value_type: String,
    pub nullable: bool,
    pub can_be_undefined: bool,
    /// The service's note on when the value is there, as served.
    pub availability: Option<String>,
    /// The guard tests on the paths above it that may be missing.
    ancestors: Vec<String>,
}

impl Offer {
    /// Whether the value may be missing or empty, so that Insert value
    /// guards it.
    pub fn guarded(&self) -> bool {
        self.can_be_undefined || self.nullable || !self.ancestors.is_empty()
    }

    /// The test that the value is there: `project.root is defined`, with
    /// each path above it that may be missing tested first, and `is not
    /// none` for a value that may be empty. `None` for a value that is
    /// always there.
    pub fn guard(&self) -> Option<String> {
        let mut tests: Vec<String> = self
            .ancestors
            .iter()
            .map(|path| format!("{path} is defined"))
            .collect();
        if self.can_be_undefined {
            tests.push(format!("{} is defined", self.path));
        }
        if self.nullable {
            tests.push(format!("{} is not none", self.path));
        }
        (!tests.is_empty()).then(|| tests.join(" and "))
    }

    /// The template text that writes the value: `{{ model.provider }}`.
    pub fn value_tag(&self) -> String {
        format!("{{{{ {} }}}}", self.path)
    }
}

/// The first part of a pattern: `model` of `model.provider`.
fn first_part(pattern: &str) -> &str {
    pattern.split('.').next().unwrap_or(pattern)
}

/// A pattern's placeholder at its end, as in `tools.<key>`: the path above
/// it. `None` for a pattern without one.
fn placeholder_parent(pattern: &str) -> Option<&str> {
    let (parent, last) = pattern.rsplit_once('.')?;
    (last.starts_with('<') && last.ends_with('>')).then_some(parent)
}

/// Whether `key` reads as one name in a template, so a dot can reach it.
fn plain_name(key: &str) -> bool {
    let mut chars = key.chars();
    chars
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// `words` as a quoted template string: a backslash and a double quote
/// are escaped, so any text reads back as itself.
pub fn quoted(words: &str) -> String {
    let escaped = words.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

/// How the template reads `key` under the path `parent`, as the service's
/// key rules say: dots for plain names, brackets for other keys
/// (`mcp["linear-team"]`).
pub fn child_path(parent: &str, key: &str) -> String {
    if plain_name(key) {
        format!("{parent}.{key}")
    } else {
        format!("{parent}[{}]", quoted(key))
    }
}

impl Served {
    pub fn new(target: Target, vocabulary: Vocabulary, context_keys: ContextKeys) -> Self {
        Self {
            target,
            vocabulary,
            context_keys,
        }
    }

    /// What `preview` served.
    pub fn of(preview: &Preview) -> Self {
        Self::new(
            preview.target(),
            preview.vocabulary().clone(),
            preview.context_keys().clone(),
        )
    }

    pub fn target(&self) -> Target {
        self.target
    }

    /// The served entries for the template kind previewed.
    fn entries(&self) -> impl Iterator<Item = &VocabularyEntry> {
        let kind = self.target.as_str();
        self.vocabulary
            .entries
            .iter()
            .filter(move |entry| entry.kinds.iter().any(|k| k == kind))
    }

    /// The id of the group `entry` falls in.
    fn group_of(&self, entry: &VocabularyEntry) -> String {
        entry
            .category
            .clone()
            .or_else(|| fallback::category(&entry.pattern).map(str::to_owned))
            .unwrap_or_else(|| first_part(&entry.pattern).to_owned())
    }

    /// Every group with an entry for the template kind, in the order to
    /// show them: the service's order when it names its groups, else the
    /// fallback words' order, with groups neither knows after them.
    pub fn groups(&self) -> Vec<Group> {
        let used: Vec<String> = self.entries().map(|entry| self.group_of(entry)).collect();
        let mut groups: Vec<Group> = match &self.vocabulary.categories {
            Some(categories) => categories
                .iter()
                .filter(|category| used.contains(&category.id))
                .map(|category| Group {
                    id: category.id.clone(),
                    title: category.title.clone(),
                    summary: Some(category.summary.clone()),
                })
                .collect(),
            None => fallback::GROUPS
                .iter()
                .filter(|(id, ..)| used.iter().any(|used| used == id))
                .map(|(id, title, summary)| Group {
                    id: (*id).to_owned(),
                    title: (*title).to_owned(),
                    summary: Some((*summary).to_owned()),
                })
                .collect(),
        };
        for id in used {
            if !groups.iter().any(|group| group.id == id) {
                groups.push(Group {
                    title: id.clone(),
                    id,
                    summary: None,
                });
            }
        }
        groups
    }

    /// The tests on the paths above `pattern` that may be missing, outer
    /// first, as the served entries for them say: `user is defined` above
    /// `user.time_zone`. The service's rule is that `is defined` checks
    /// one level below a value that exists.
    fn ancestors(&self, pattern: &str) -> Vec<String> {
        let parts: Vec<&str> = pattern.split('.').collect();
        (1..parts.len())
            .map(|length| parts[..length].join("."))
            .filter(|above| {
                self.entries()
                    .any(|entry| entry.pattern == *above && entry.can_be_undefined)
            })
            .collect()
    }

    /// The keys the context served under the path `parent`: the tools
    /// under `tools`, the capabilities under `harness.capabilities`.
    pub fn keys(&self, parent: &str) -> Vec<&str> {
        self.context_keys
            .0
            .get(parent)
            .map(|keys| keys.0.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// Every value Insert value offers, in group order: each served entry
    /// that holds a value rather than a group of them or a function, with
    /// a placeholder filled in once for each served key (for options, each
    /// of the author's own options). A placeholder nothing fills offers
    /// nothing.
    pub fn offers(&self, options: &Options) -> Vec<Offer> {
        let mut offers = Vec::new();
        for entry in self.entries() {
            if matches!(entry.value_type.as_str(), "map" | "function")
                || entry.pattern.contains("**")
            {
                continue;
            }
            let group = self.group_of(entry);
            let ancestors = self.ancestors(&entry.pattern);
            let offer = |path: String, title: String, key: Option<String>| Offer {
                path,
                title,
                group: group.clone(),
                pattern: entry.pattern.clone(),
                key,
                value_type: entry.value_type.clone(),
                nullable: entry.nullable,
                can_be_undefined: entry.can_be_undefined,
                availability: entry.availability.clone(),
                ancestors: ancestors.clone(),
            };
            match placeholder_parent(&entry.pattern) {
                None => {
                    let title = entry
                        .title
                        .clone()
                        .or_else(|| fallback::title(&entry.pattern).map(str::to_owned))
                        .unwrap_or_else(|| entry.pattern.clone());
                    offers.push(offer(entry.pattern.clone(), title, None));
                }
                Some("options") => {
                    for option in options.own().unwrap_or_default() {
                        offers.push(offer(
                            child_path("options", &option.id),
                            option.title.clone(),
                            Some(option.id.clone()),
                        ));
                    }
                }
                Some(parent) if !parent.contains('<') => {
                    for key in self.keys(parent) {
                        offers.push(offer(
                            child_path(parent, key),
                            key_words(key),
                            Some(key.to_owned()),
                        ));
                    }
                }
                Some(_) => {}
            }
        }
        let order: Vec<String> = self.groups().into_iter().map(|group| group.id).collect();
        offers.sort_by_key(|offer| order.iter().position(|id| *id == offer.group));
        offers
    }

    /// The served patterns of group `id`, for a group no words describe.
    pub fn patterns(&self, id: &str) -> Vec<&str> {
        self.entries()
            .filter(|entry| self.group_of(entry) == id)
            .map(|entry| entry.pattern.as_str())
            .collect()
    }

    /// The service's note on when the value at `pattern` is there.
    pub fn availability(&self, pattern: &str) -> Option<&str> {
        self.entries()
            .find(|entry| entry.pattern == pattern)
            .and_then(|entry| entry.availability.as_deref())
    }
}

/// What a group says in the list of template inputs: its summary, or for
/// a group no words describe, its served paths.
pub fn group_words(served: &Served, group: &Group) -> String {
    group
        .summary
        .clone()
        .unwrap_or_else(|| served.patterns(&group.id).join(", "))
}

/// Whether `offer` matches what was typed in the search field: its title
/// or its path holds it, in any case. Empty matches everything.
pub fn matches(offer: &Offer, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    query.is_empty()
        || offer.title.to_lowercase().contains(&query)
        || offer.path.to_lowercase().contains(&query)
}

// --- Template text --------------------------------------------------------------

/// `text` with the bytes `range` wrapped in the condition `open`, and where
/// the wrapping went. Whole lines get the tags on lines of their own;
/// inside a line the tags go round the text on the same line. A range
/// ending with its line's line break leaves the line break after the
/// closing tag. `range` must lie on character boundaries of `text`.
pub fn wrap_in(text: &str, range: Range<usize>, open: &str) -> (String, Inserted) {
    let Range { start, mut end } = range;
    if end > start && text[start..end].ends_with('\n') {
        end -= 1;
    }
    let starts_line = start == 0 || text[..start].ends_with('\n');
    let ends_line = end == text.len() || text[end..].starts_with('\n');
    let break_ = if starts_line && ends_line { "\n" } else { "" };
    let mut out = String::with_capacity(text.len() + open.len() + END_IF.len() + 2);
    out.push_str(&text[..start]);
    out.push_str(open);
    out.push_str(break_);
    let body_start = out.len();
    out.push_str(&text[start..end]);
    let body_end = out.len();
    out.push_str(break_);
    out.push_str(END_IF);
    let whole_end = out.len();
    out.push_str(&text[end..]);
    (
        out,
        Inserted {
            whole: start..whole_end,
            body: body_start..body_end,
        },
    )
}

/// The sentence of `text` holding the bytes `range`: from the end of the
/// sentence before it on the same line, or the line's start, to its own
/// closing `.`, `!` or `?`, or the line's end. A range over several lines
/// takes those lines whole.
pub fn sentence_around(text: &str, range: Range<usize>) -> Range<usize> {
    let line_start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[range.end..]
        .find('\n')
        .map_or(text.len(), |at| range.end + at);
    if text[range.start..range.end].contains('\n') {
        return line_start..line_end;
    }
    let ends = |at: usize, c: char| {
        matches!(c, '.' | '!' | '?')
            && text[at + 1..line_end]
                .chars()
                .next()
                .is_none_or(char::is_whitespace)
    };
    let start = text[line_start..range.start]
        .char_indices()
        .filter(|&(at, c)| ends(line_start + at, c))
        .map(|(at, c)| line_start + at + c.len_utf8())
        .next_back()
        .map_or(line_start, |after| {
            after + (text[after..range.start].len() - text[after..range.start].trim_start().len())
        });
    // A selection that ends its sentence ends there.
    let closed = range.end > range.start
        && text[..range.end].ends_with(['.', '!', '?'])
        && ends(
            range.end - 1,
            text[range.end - 1..].chars().next().unwrap_or(' '),
        );
    let end = if closed {
        range.end
    } else {
        text[range.end..line_end]
            .char_indices()
            .find(|&(at, c)| ends(range.end + at, c))
            .map_or(line_end, |(at, c)| range.end + at + c.len_utf8())
    };
    start..end
}

// --- Insert value -----------------------------------------------------------------

/// What happens to the text around a value that may be missing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Guard {
    /// The whole sentence holding it is left out.
    #[default]
    Sentence,
    /// Only the value is left out; the sentence stays.
    Value,
}

impl Guard {
    pub const ALL: [Guard; 2] = [Guard::Sentence, Guard::Value];

    pub fn words(self) -> &'static str {
        match self {
            Guard::Sentence => LEAVE_SENTENCE,
            Guard::Value => LEAVE_VALUE,
        }
    }
}

/// The Insert value dialog's form: where it inserts, taken from the
/// instructions at one revision, what is searched for, the group shown,
/// the value picked and its guard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    revision: u64,
    range: Range<usize>,
    selected: String,
    query: String,
    group: Option<String>,
    picked: Option<String>,
    guard: Guard,
}

/// The template text Insert value would write, and where.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Snippet {
    /// The bytes of the instructions it takes the place of.
    pub replaces: Range<usize>,
    /// The text that goes there.
    pub text: String,
    /// Where the value itself goes in `text`.
    pub value: Range<usize>,
}

impl Value {
    /// The form for inserting at the bytes `selection` of the instructions,
    /// in either order. `None` when the instructions can't change or the
    /// selection doesn't lie in them on character boundaries.
    pub fn new(instructions: &Instructions, selection: Range<usize>) -> Option<Self> {
        if !instructions.editable() {
            return None;
        }
        let text = instructions.text()?;
        let range = selection.start.min(selection.end)..selection.start.max(selection.end);
        let selected = text.get(range.clone())?.to_owned();
        Some(Self {
            revision: instructions.revision(),
            range,
            selected,
            query: String::new(),
            group: None,
            picked: None,
            guard: Guard::default(),
        })
    }

    pub fn query(&self) -> &str {
        &self.query
    }

    pub fn guard(&self) -> Guard {
        self.guard
    }

    /// Takes what the search field holds. Returns whether it changed.
    pub fn set_query(&mut self, query: &str) -> bool {
        if self.query == query {
            return false;
        }
        self.query = query.to_owned();
        true
    }

    /// Shows group `id`, from its first value, with the search cleared.
    /// Returns whether the form changed.
    pub fn pick_group(&mut self, id: &str) -> bool {
        if self.group.as_deref() == Some(id) && self.query.is_empty() && self.picked.is_none() {
            return false;
        }
        self.group = Some(id.to_owned());
        self.query.clear();
        self.picked = None;
        true
    }

    /// Picks the value at `path`. Returns whether the form changed.
    pub fn pick(&mut self, path: &str) -> bool {
        if self.picked.as_deref() == Some(path) {
            return false;
        }
        self.picked = Some(path.to_owned());
        true
    }

    pub fn set_guard(&mut self, guard: Guard) -> bool {
        if self.guard == guard {
            return false;
        }
        self.guard = guard;
        true
    }

    /// The groups to pick from: those with a value to offer.
    pub fn groups(&self, served: &Served, offers: &[Offer]) -> Vec<Group> {
        served
            .groups()
            .into_iter()
            .filter(|group| offers.iter().any(|offer| offer.group == group.id))
            .collect()
    }

    /// The group shown with no search: the one picked while it has values,
    /// else the first that has.
    fn current_group<'a>(&'a self, offers: &'a [Offer]) -> Option<&'a str> {
        self.group
            .as_deref()
            .filter(|id| offers.iter().any(|offer| offer.group == *id))
            .or_else(|| offers.first().map(|offer| offer.group.as_str()))
    }

    /// The values shown: with no search, the current group's; with one,
    /// every match in every group.
    pub fn shown<'a>(&self, offers: &'a [Offer]) -> Vec<&'a Offer> {
        if self.query.trim().is_empty() {
            let group = self.current_group(offers);
            offers
                .iter()
                .filter(|offer| Some(offer.group.as_str()) == group)
                .collect()
        } else {
            offers
                .iter()
                .filter(|offer| matches(offer, &self.query))
                .collect()
        }
    }

    /// The value picked: the one the person picked while it is shown, else
    /// the first shown.
    pub fn picked<'a>(&self, offers: &'a [Offer]) -> Option<&'a Offer> {
        let shown = self.shown(offers);
        shown
            .iter()
            .find(|offer| Some(offer.path.as_str()) == self.picked.as_deref())
            .or(shown.first())
            .copied()
    }

    /// The group marked in the list of groups: the picked value's, or with
    /// nothing to pick, the current one.
    pub fn marked<'a>(&'a self, offers: &'a [Offer]) -> Option<&'a str> {
        self.picked(offers)
            .map(|offer| offer.group.as_str())
            .or_else(|| self.current_group(offers))
    }

    /// The text Insert would write for `offer` into `text`, the
    /// instructions as the form took them.
    pub fn snippet(&self, text: &str, offer: &Offer) -> Option<Snippet> {
        if text.get(self.range.clone()) != Some(self.selected.as_str()) {
            return None;
        }
        let value = offer.value_tag();
        let Some(guard) = offer.guard() else {
            return Some(Snippet {
                replaces: self.range.clone(),
                value: 0..value.len(),
                text: value,
            });
        };
        let open = format!("{{% if {guard} %}}");
        match self.guard {
            Guard::Value => {
                let start = open.len();
                Some(Snippet {
                    replaces: self.range.clone(),
                    value: start..start + value.len(),
                    text: format!("{open}{value}{END_IF}"),
                })
            }
            Guard::Sentence => {
                let sentence = sentence_around(text, self.range.clone());
                let mut body = String::new();
                body.push_str(&text[sentence.start..self.range.start]);
                let value_at = body.len();
                body.push_str(&value);
                body.push_str(&text[self.range.end..sentence.end]);
                let local = format!("{}{body}{}", &text[..sentence.start], &text[sentence.end..]);
                let body_range = sentence.start..sentence.start + body.len();
                let (wrapped, inserted) = wrap_in(&local, body_range, &open);
                let whole = inserted.whole;
                let value_start = inserted.body.start - whole.start + value_at;
                Some(Snippet {
                    replaces: sentence,
                    text: wrapped[whole].to_owned(),
                    value: value_start..value_start + value.len(),
                })
            }
        }
    }

    /// Inserts the picked value into `instructions`, when they may change
    /// and haven't since the form took its selection, and the value is
    /// still served.
    pub fn insert(
        &self,
        instructions: &mut Instructions,
        offers: &[Offer],
    ) -> Result<Inserted, Refused> {
        if !instructions.editable() {
            return Err(Refused::NotEditable);
        }
        if instructions.revision() != self.revision {
            return Err(Refused::Moved);
        }
        let offer = self.picked(offers).ok_or(Refused::Gone)?;
        let text = instructions.text().ok_or(Refused::NotEditable)?;
        let snippet = self.snippet(text, offer).ok_or(Refused::Moved)?;
        let mut out = String::with_capacity(text.len() + snippet.text.len());
        out.push_str(&text[..snippet.replaces.start]);
        out.push_str(&snippet.text);
        out.push_str(&text[snippet.replaces.end..]);
        let start = snippet.replaces.start;
        instructions.set_text(&out);
        Ok(Inserted {
            whole: start..start + snippet.text.len(),
            body: start + snippet.value.start..start + snippet.value.end,
        })
    }
}

// --- Insert condition on served inputs ----------------------------------------------

/// What one condition tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Input {
    /// A value, at its path, compared with what the person types.
    Value(String),
    /// Whether the key `key` under the path `parent` (a tool under
    /// `tools`) is available.
    Presence { parent: String, key: String },
}

/// One kind of presence test: a served `<parent>.<key>` entry that says
/// yes or no, and the keys the context served under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kind {
    pub parent: String,
    pub title: String,
    pub keys: Vec<String>,
}

impl Served {
    /// The values a condition may compare: those with text or a number,
    /// written out in full (no placeholder) and not an author's option,
    /// which has a condition of its own.
    pub fn compared(&self, options: &Options) -> Vec<Offer> {
        self.offers(options)
            .into_iter()
            .filter(|offer| offer.key.is_none())
            .filter(|offer| matches!(offer.value_type.as_str(), "string" | "number"))
            .collect()
    }

    /// The presence tests a condition may make: each served yes-or-no
    /// entry under a path whose keys the context served.
    pub fn kinds(&self) -> Vec<Kind> {
        self.entries()
            .filter(|entry| entry.value_type == "boolean")
            .filter_map(|entry| placeholder_parent(&entry.pattern))
            .filter(|parent| !parent.contains('<'))
            .filter_map(|parent| {
                let keys: Vec<String> = self.keys(parent).into_iter().map(str::to_owned).collect();
                (!keys.is_empty()).then(|| Kind {
                    parent: parent.to_owned(),
                    title: fallback::kind(parent).map_or_else(|| parent.to_owned(), str::to_owned),
                    keys,
                })
            })
            .collect()
    }
}

/// One condition of the form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub input: Input,
    /// Whether it tests the opposite: "is not", "is not available".
    pub negated: bool,
    /// What a value is compared with, as typed.
    pub value: String,
}

/// The longest a line of a condition's opening tag runs before its next
/// test goes on a line of its own.
const TAG_LINE: usize = 72;

/// The Insert condition dialog's form on served inputs: the selection it
/// wraps, taken from the instructions at one revision, its conditions and
/// whether all or any must hold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    revision: u64,
    range: Range<usize>,
    selected: String,
    rows: Vec<Row>,
    any: bool,
}

/// The first input a new condition offers: the first value to compare, or
/// the first presence test.
fn first_input(served: &Served, options: &Options) -> Option<Input> {
    served
        .compared(options)
        .first()
        .map(|offer| Input::Value(offer.path.clone()))
        .or_else(|| {
            let kind = served.kinds().into_iter().next()?;
            Some(Input::Presence {
                key: kind.keys.first()?.clone(),
                parent: kind.parent,
            })
        })
}

impl Rows {
    /// The form for wrapping the bytes `selection` of the instructions, in
    /// either order, with one condition on the first served input. `None`
    /// when the instructions can't change, the selection doesn't lie in
    /// them, or nothing served can be tested.
    pub fn new(
        instructions: &Instructions,
        served: &Served,
        options: &Options,
        selection: Range<usize>,
    ) -> Option<Self> {
        if !instructions.editable() {
            return None;
        }
        let text = instructions.text()?;
        let range = selection.start.min(selection.end)..selection.start.max(selection.end);
        let selected = text.get(range.clone())?.to_owned();
        let input = first_input(served, options)?;
        Some(Self {
            revision: instructions.revision(),
            range,
            selected,
            rows: vec![Row {
                input,
                negated: false,
                value: String::new(),
            }],
            any: false,
        })
    }

    /// The selection the form wraps, as the instructions held it.
    pub fn selection(&self) -> Range<usize> {
        self.range.clone()
    }

    pub fn selected(&self) -> &str {
        &self.selected
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn any(&self) -> bool {
        self.any
    }

    pub fn set_any(&mut self, any: bool) -> bool {
        if self.any == any {
            return false;
        }
        self.any = any;
        true
    }

    /// Adds a condition on the first served input. Returns whether it did.
    pub fn add(&mut self, served: &Served, options: &Options) -> bool {
        let Some(input) = first_input(served, options) else {
            return false;
        };
        self.rows.push(Row {
            input,
            negated: false,
            value: String::new(),
        });
        true
    }

    /// Removes condition `at`, while another is left. Returns whether it
    /// did.
    pub fn remove(&mut self, at: usize) -> bool {
        if self.rows.len() < 2 || at >= self.rows.len() {
            return false;
        }
        self.rows.remove(at);
        true
    }

    /// Makes condition `at` test `input`, from a fresh value. Returns
    /// whether it changed.
    pub fn set_input(&mut self, at: usize, input: Input) -> bool {
        let Some(row) = self.rows.get_mut(at) else {
            return false;
        };
        if row.input == input {
            return false;
        }
        let same_kind = matches!((&row.input, &input), (Input::Presence { parent: a, .. }, Input::Presence { parent: b, .. }) if a == b);
        if !same_kind {
            row.value.clear();
            row.negated = false;
        }
        row.input = input;
        true
    }

    pub fn set_negated(&mut self, at: usize, negated: bool) -> bool {
        match self.rows.get_mut(at) {
            Some(row) if row.negated != negated => {
                row.negated = negated;
                true
            }
            _ => false,
        }
    }

    pub fn set_value(&mut self, at: usize, value: &str) -> bool {
        match self.rows.get_mut(at) {
            Some(row) if row.value != value => {
                row.value = value.to_owned();
                true
            }
            _ => false,
        }
    }

    /// The template test of condition `row`, when it is complete and what
    /// it tests is still served: `model.provider == "openai"`,
    /// `tools.web_search`.
    fn test(row: &Row, served: &Served, options: &Options) -> Option<String> {
        match &row.input {
            Input::Value(path) => {
                let offer = served
                    .compared(options)
                    .into_iter()
                    .find(|offer| offer.path == *path)?;
                let typed = row.value.trim();
                if typed.is_empty() {
                    return None;
                }
                let value = if offer.value_type == "number" {
                    let number: f64 = typed.parse().ok()?;
                    if !number.is_finite() {
                        return None;
                    }
                    typed.to_owned()
                } else {
                    quoted(typed)
                };
                let op = if row.negated { "!=" } else { "==" };
                Some(format!("{path} {op} {value}"))
            }
            Input::Presence { parent, key } => {
                served.keys(parent).contains(&key.as_str()).then(|| {
                    let path = child_path(parent, key);
                    if row.negated {
                        format!("not {path}")
                    } else {
                        path
                    }
                })
            }
        }
    }

    /// The condition's opening tag, when every condition is complete. A
    /// tag that would run long goes on over further lines, each further
    /// test on a line of its own.
    pub fn open_tag(&self, served: &Served, options: &Options) -> Option<String> {
        let tests: Vec<String> = self
            .rows
            .iter()
            .map(|row| Self::test(row, served, options))
            .collect::<Option<_>>()?;
        let join = if self.any { "or" } else { "and" };
        let mut tag = String::from("{% if ");
        let mut line_start = 0;
        for (at, test) in tests.iter().enumerate() {
            if at > 0 {
                let line = tag.len() - line_start;
                if line + join.len() + test.len() + 2 > TAG_LINE {
                    tag.push_str("\n    ");
                    line_start = tag.len() - 4;
                } else {
                    tag.push(' ');
                }
                tag.push_str(join);
                tag.push(' ');
            }
            tag.push_str(test);
        }
        tag.push_str(" %}");
        Some(tag)
    }

    /// The text Insert would write in place of the selection: the opening
    /// tag, the selected text and the closing tag.
    pub fn snippet(&self, text: &str, served: &Served, options: &Options) -> Option<String> {
        if text.get(self.range.clone()) != Some(self.selected.as_str()) {
            return None;
        }
        let open = self.open_tag(served, options)?;
        let (wrapped, inserted) = wrap_in(text, self.range.clone(), &open);
        Some(wrapped[inserted.whole].to_owned())
    }

    /// Wraps the selection in `instructions` in the form's condition, when
    /// they may change and haven't since the selection was taken, and every
    /// condition is complete and still served.
    pub fn insert(
        &self,
        instructions: &mut Instructions,
        served: &Served,
        options: &Options,
    ) -> Result<Inserted, Refused> {
        if !instructions.editable() {
            return Err(Refused::NotEditable);
        }
        if instructions.revision() != self.revision {
            return Err(Refused::Moved);
        }
        let open = self.open_tag(served, options).ok_or(Refused::Gone)?;
        let text = instructions.text().ok_or(Refused::NotEditable)?;
        if text.get(self.range.clone()) != Some(self.selected.as_str()) {
            return Err(Refused::Moved);
        }
        let (wrapped, inserted) = wrap_in(text, self.range.clone(), &open);
        instructions.set_text(&wrapped);
        Ok(inserted)
    }
}

// --- Words for an older service ------------------------------------------------------

/// Words for a service that serves no titles or groups of its own. They
/// only label served paths and add none: what is offered is always the
/// served entries, and a path with no words here shows itself. A service
/// that names its entries and groups is taken at its word instead.
///
/// The words are the ones the service itself serves since it began naming
/// its vocabulary (the persona-authoring-v1.2
/// recordings), so an older service reads the same as a newer one.
pub mod fallback {
    /// The groups, in the order to show them: id, title and summary.
    pub const GROUPS: &[(&str, &str, &str)] = &[
        (
            "agent",
            "This Fonso",
            "Who the Fonso is: its name, role, project and who it works with.",
        ),
        (
            "user",
            "User profile",
            "What the person set about themselves in their profile.",
        ),
        ("model", "Model", "The model this chat runs on."),
        (
            "harness",
            "Harness",
            "The program that runs the chat, and the features it supports.",
        ),
        (
            "tools",
            "Tools and capabilities",
            "Which tools, MCP servers, modules and capabilities this Fonso has.",
        ),
        (
            "options",
            "Persona options",
            "The choices the person made for this persona's options.",
        ),
        (
            "project",
            "Project and computer",
            "The project folder, and the computer the chat runs on.",
        ),
        (
            "threads_limits",
            "Threads and limits",
            "Whether threads are on, and how many sidekick readers may run at once.",
        ),
        (
            "settings",
            "Settings",
            "Agent Coordination settings that shape what the Fonso is told.",
        ),
        (
            "worker",
            "Worker templates",
            "Values only worker templates get: the task's demand, its contract and its lane.",
        ),
        (
            "helpers",
            "Template helpers",
            "Functions you can call inside a template.",
        ),
    ];

    /// The group of the served path `pattern`, by its first part.
    pub fn category(pattern: &str) -> Option<&'static str> {
        Some(match super::first_part(pattern) {
            "options" => "options",
            "agent" => "agent",
            "user" => "user",
            "model" => "model",
            "harness" => "harness",
            "tools" | "mcp" | "modules" | "capabilities" => "tools",
            "project" | "env" => "project",
            "threads" | "limits" => "threads_limits",
            "config" => "settings",
            "demand" => "worker",
            "range" | "dict" => "helpers",
            _ => return None,
        })
    }

    /// What the served path `pattern` is called.
    pub fn title(pattern: &str) -> Option<&'static str> {
        Some(match pattern {
            "range" => "Number range",
            "dict" => "Make a map",
            "threads" => "Threads on",
            "project" => "Project",
            "project.root" => "Project folder",
            "options" => "Persona options",
            "options.<option_id>" => "Option value",
            "agent" => "Fonso",
            "agent.name" => "Fonso name",
            "agent.agent_id" => "Fonso ID",
            "agent.project" => "Project ID",
            "agent.workspace" => "Workspace ID",
            "agent.role" => "Role",
            "agent.purpose" => "Purpose",
            "agent.supervisor_name" => "Supervisor's name",
            "agent.workspace_name" => "Workspace name",
            "agent.reports" => "Fonsos that report to it",
            "agent.reports_to" => "Reports to",
            "user" => "User",
            "user.name" => "Name",
            "user.address_as" => "Address as",
            "user.pronouns" => "Pronouns",
            "user.computer_savviness" => "Computer savviness",
            "user.verbosity" => "Verbosity",
            "user.time_zone" => "Time zone",
            "user.effective_expertise" => "Expertise",
            "user.effective_expertise.text" => "Expertise text",
            "user.effective_expertise.from" => "Expertise source",
            "user.effective_expertise.from.kind" => "Source kind",
            "user.effective_expertise.from.id" => "Source ID",
            "model" => "Model",
            "model.provider" => "Provider",
            "model.id" => "Model ID",
            "model.family" => "Model family",
            "model.variant" => "Variant",
            "harness" => "Harness",
            "harness.id" => "Harness ID",
            "harness.capabilities" => "Harness features",
            "harness.capabilities.<key>" => "Harness feature",
            "tools" => "Tools",
            "mcp" => "MCP servers",
            "modules" => "Modules",
            "tools.<key>" => "Tool available",
            "mcp.<key>" => "MCP server available",
            "modules.<key>" => "Module available",
            "capabilities" => "Capabilities",
            "capabilities.**" => "Capability detail",
            "demand" => "Task demand",
            "demand.iq" => "Reasoning demand",
            "demand.eq" => "Judgment demand",
            "config" => "Settings",
            "config.tools" => "Tool settings",
            "config.tools.mode" => "Tool mode",
            "config.board" => "Board settings",
            "config.board.enabled" => "Board on",
            "config.athena" => "Athena settings",
            "config.athena.enabled" => "Athena on",
            "config.status_line" => "Status line settings",
            "config.status_line.gh" => "GitHub in status line",
            "config.substrates" => "Runner settings",
            "config.substrates.default" => "Default runner",
            "config.substrates.workloads" => "Runners by workload",
            "config.substrates.workloads.<key>" => "Workload runner",
            "env" => "Computer",
            "env.os" => "Operating system",
            "env.timezone" => "Computer time zone",
            "env.locale" => "Locale",
            "limits" => "Limits",
            "limits.sidekick_readers" => "Sidekick readers at once",
            _ => return None,
        })
    }

    /// What one key under the path `parent` is, in a presence test. The
    /// service titles the entry ("Tool available"), not one key of it, so
    /// these words stay the app's.
    pub fn kind(parent: &str) -> Option<&'static str> {
        Some(match parent {
            "tools" => "Tool",
            "mcp" => "MCP server",
            "modules" => "Module",
            "harness.capabilities" => "Harness feature",
            _ => return None,
        })
    }
}
