//! The call reader's View, arranged from information the reader already holds.

use std::{collections::HashSet, ops::Range, sync::Arc};

use serde_json::{Map, Value, from_str};

use super::call_dialog::{LaidOut, Piece, Raw, kept, page::Tree};
pub use super::call_dialog::{Outcome, PartHunk, Tone};
use crate::{
    unified_diff::DiffLine,
    wire::{
        tool_display::{Record, Slot},
        transcript,
    },
};

pub mod aft;
mod archive;
pub mod file_open;
mod other;
pub mod page;
mod prefrontal;
mod read_file;
pub mod resumed;
mod submitted;
pub use alfonso_chat::summed;
pub use read_file::ReadMarkdown;

/// A heading and the ordered parts below it in the call reader.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub head: Option<Head>,
    pub action: Option<Action>,
    pub parts: Vec<Part>,
}

/// A single button beside the facts that opens something the app can read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    pub label: String,
    pub opens: Opens,
}

/// Where a View's button leads. Other destinations have no button yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opens {
    Work(String),
    Ask(String),
    Link(String),
}

impl Action {
    /// Keep a button only for a destination this app understands and can name.
    pub fn from_ref(label: impl Into<String>, kind: &str, id: &str) -> Option<Self> {
        if id.trim().is_empty() {
            return None;
        }
        let opens = match kind {
            "work" => Opens::Work(id.into()),
            "ask" => Opens::Ask(id.into()),
            "link" => Opens::Link(id.into()),
            _ => return None,
        };
        Some(Self {
            label: label.into(),
            opens,
        })
    }
}

/// A tool-specific title, mark, subtitle and outcome in place of the generic ones.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    pub icon: Icon,
    pub title: String,
    pub beside: Option<String>,
    pub outcome: Option<Outcome>,
}

/// A mark beside a heading, fact or row, independent of the drawing toolkit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Command,
    Folder,
    Server,
    Timer,
    File,
    Image,
    Search,
    Change,
    Message,
    Room,
    Work,
    Rows,
    Archive,
    Control,
}

/// The mark on a state line describes what its words are about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StateKind {
    Running,
    Ended(CompletionMark),
    Accepted(CompletionMark),
    Failed,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompletionMark {
    Check,
    Package,
}

impl StateKind {
    pub fn tone(self) -> Tone {
        match self {
            Self::Running | Self::Ended(_) | Self::Info => Tone::Muted,
            Self::Accepted(_) => Tone::Success,
            Self::Failed => Tone::Danger,
        }
    }
}

/// One visible section of the call's view, in reading order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    /// A small caption, its inline facts, and the exact text its Copy takes.
    Caption {
        label: String,
        facts: Vec<String>,
        copies: Option<String>,
    },
    /// A wrapped code card, with a gap between the start and end when folded.
    Output {
        text: String,
        fold: Fold,
        format: Format,
    },
    /// A line of quiet facts, such as where a command ran.
    Facts(Vec<Fact>),
    /// The outcome of a call quoted inside another call's answer.
    Outcome(Outcome),
    /// A card of labelled facts, with a refusal above the rows when given.
    Table {
        rows: Vec<TableRow>,
        refusal: Option<Refusal>,
    },
    /// What happened, such as a refusal or a command moved to the background.
    State {
        kind: StateKind,
        words: String,
        beside: Option<String>,
    },
    /// A quiet explanation, optionally with an information mark or a dashed outline.
    Hint { text: String, style: HintStyle },
    /// Numbered lines of one file and a note when not all lines are shown.
    Lines {
        path: String,
        first: u64,
        lines: Vec<String>,
        /// The call asked for some of the file's lines, or some are missing.
        /// Then the page says which lines these are, and not only how many.
        some_of_file: bool,
        more: Option<String>,
    },
    /// Numbered lines whose positions can be separated, such as file symbols.
    LinesAt {
        path: String,
        label: String,
        rows: Vec<(u64, String)>,
        more: Option<String>,
    },
    /// Search matches grouped by file, with the matches marked in the lines.
    Matches(Vec<FileMatches>),
    /// Search hits grouped by source instead of numbered file lines.
    SourceMatches(Vec<SourceMatches>),
    /// File cards showing the lines a call changed.
    Changes(Vec<Change>),
    /// A picture the call read or made, with the file name beneath it.
    Picture(StoredFile),
    /// A returned picture the view did not name, with no words of its own to copy.
    AttachedPicture(StoredFile),
    /// Words in a Markdown card, such as a message or brief.
    Words {
        text: String,
        fold: Option<WordsFold>,
    },
    /// The sender and recipients, with an optional quiet delivery note.
    Parties {
        from: String,
        to: Vec<String>,
        note: Option<String>,
    },
    /// A list with a label, optional second line and status on each row.
    Rows(Vec<Row>),
}

/// Runs of consecutive lines in display order. A gap has no text for the
/// lexer, so a token open on one side of it must not carry across to the other.
pub fn source_runs(numbers: impl IntoIterator<Item = u64>) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut start = 0;
    let mut end = 0;
    let mut previous = None;
    for number in numbers {
        if previous.is_some() && previous != number.checked_sub(1) {
            runs.push(start..end);
            start = end;
        }
        end += 1;
        previous = Some(number);
    }
    if start < end {
        runs.push(start..end);
    }
    runs
}

/// A small icon or field name beside a fact's value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fact {
    pub icon: Option<Icon>,
    pub label: Option<String>,
    pub text: String,
    /// The complete value when the displayed text is only a short form.
    pub copies: Option<String>,
}

/// A fact's quiet name, wrapping value and optional short code at the right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TableRow {
    pub name: String,
    pub text: String,
    pub code: Option<String>,
}

/// The reason a call did not act, above the facts about what it tried to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refusal {
    pub title: String,
    pub detail: Option<String>,
}

/// The treatment of a quiet note beneath or in place of a part.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HintStyle {
    Quiet,
    Info,
    Dashed,
}

/// The number of characters in a Markdown card with a collapsed preview.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordsFold {
    characters: usize,
}

impl WordsFold {
    pub const ABOVE: usize = 800;

    fn for_text(text: &str) -> Option<Self> {
        // Briefs and transcripts over 800 Unicode scalar values start folded.
        // Neither the fold choice nor its count depends on the window width.
        let characters = text.chars().count();
        (characters > Self::ABOVE).then_some(Self { characters })
    }

    pub fn caption(&self) -> String {
        let digits = self.characters.to_string();
        let mut caption = String::new();
        for (i, digit) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                caption.push(',');
            }
            caption.push(digit);
        }
        caption.push_str(" characters");
        caption
    }
}

/// How the code card keeps the beginning and end of long text in sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    Whole,
    Preview { head: usize, tail: usize },
}

impl Fold {
    pub const OUTPUT: Self = Self::Preview { head: 17, tail: 7 };

    pub fn pieces(self, text: &str, expanded: bool) -> Vec<Piece<'_>> {
        match (self, expanded) {
            (Self::Preview { head, tail }, false) => kept(text, head, tail),
            _ => vec![Piece::Text(0..text.len(), text)],
        }
    }
}

/// How the code card treats the text it displays.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Format {
    Literal,
    Json,
    /// Colour the source using the language of this filename.
    Source(&'static str),
}

/// A search result card headed by a file path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileMatches {
    pub path: String,
    pub lines: Vec<MatchLine>,
}

/// The source line, its number and the byte ranges visibly marked as matches.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchLine {
    pub number: u64,
    pub text: String,
    pub spans: Vec<Range<usize>>,
}

/// A card for hits in one source, such as a message, memory, note or commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceMatches {
    pub icon: Icon,
    pub name: String,
    pub detail: Option<String>,
    pub lines: Vec<MatchText>,
}

/// One unnumbered excerpt, with the matching UTF-8 byte ranges marked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchText {
    pub text: String,
    pub spans: Vec<Range<usize>>,
}

/// One changed file and its numbered or unnumbered sections of changes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: String,
    pub hunks: Vec<PartHunk>,
}

/// A named picture and the reference a transcript gives for fetching it.
/// Bytes are present only when the reader already holds them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredFile {
    pub name: String,
    pub detail: Option<String>,
    pub bytes: Option<Arc<[u8]>>,
    pub sha256: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The most pictures of one call whose thumbnails a dialog may read.
pub const PICTURE_READ_LIMIT: usize = 8;

/// Which picture parts can have a frame or thumbnail, and how many later
/// pictures are represented by their details alone.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PictureBudget {
    pub drawn: Vec<usize>,
    pub hidden: Vec<usize>,
    pub not_shown: usize,
}

/// A picture named by the view claims a place before one added from its media.
pub fn picture_budget(view: &View) -> PictureBudget {
    let mut budget = PictureBudget::default();
    let mut pictures = PictureSelection::default();
    for attached in [false, true] {
        for (at, part) in view.parts.iter().enumerate() {
            let file = match (attached, part) {
                (false, Part::Picture(file)) | (true, Part::AttachedPicture(file)) => file,
                _ => continue,
            };
            match pictures.take(file.sha256.as_deref()) {
                PicturePlace::Frame => budget.drawn.push(at),
                PicturePlace::Duplicate => budget.hidden.push(at),
                PicturePlace::OverLimit if attached => budget.hidden.push(at),
                PicturePlace::OverLimit => {}
            }
        }
    }
    budget.not_shown = pictures.not_shown;
    budget
}

#[derive(Default)]
struct PictureSelection<'a> {
    seen: HashSet<&'a str>,
    shown: usize,
    not_shown: usize,
}

enum PicturePlace {
    Frame,
    Duplicate,
    OverLimit,
}

impl<'a> PictureSelection<'a> {
    fn take(&mut self, digest: Option<&'a str>) -> PicturePlace {
        if digest.is_some_and(|digest| !self.seen.insert(digest)) {
            return PicturePlace::Duplicate;
        }
        if self.shown == PICTURE_READ_LIMIT {
            self.not_shown += 1;
            return PicturePlace::OverLimit;
        }
        self.shown += 1;
        PicturePlace::Frame
    }
}

/// Supplement what the page already shows, without adding to its copied words.
fn attached_pictures(media: &[transcript::ToolFile]) -> impl Iterator<Item = StoredFile> + '_ {
    media
        .iter()
        .filter(|file| is_attachment(file))
        .filter_map(|file| {
            let mut picture = returned_picture(file)?;
            if let Some(name) = file.name.as_ref().filter(|name| !name.trim().is_empty()) {
                picture.name.clone_from(name);
            }
            if let (Some(detail), Some(bytes)) = (&mut picture.detail, file.bytes) {
                detail.push_str(" · ");
                detail.push_str(&crate::sizes::size(bytes));
            }
            Some(picture)
        })
}

fn is_attachment(file: &transcript::ToolFile) -> bool {
    file.sha256
        .as_deref()
        .is_some_and(|digest| !digest.is_empty())
        && file
            .mime
            .as_deref()
            .is_some_and(|mime| mime.starts_with("image/"))
}

/// A picture a call returned, named by its kind and size. The transcript
/// carries a reference to the picture, not its bytes; a file that isn't a
/// picture has none.
pub(in crate::panes::call_view) fn returned_picture(
    file: &transcript::ToolFile,
) -> Option<StoredFile> {
    let mime = file.mime.as_deref()?.strip_prefix("image/")?;
    let dimensions = file.width.zip(file.height);
    let detail = dimensions.map_or_else(
        || mime.to_ascii_uppercase(),
        |(width, height)| format!("{} · {width} × {height}", mime.to_ascii_uppercase()),
    );
    Some(StoredFile {
        name: "Picture".into(),
        detail: Some(detail),
        bytes: None,
        sha256: file.sha256.clone(),
        width: file.width,
        height: file.height,
    })
}

/// A list entry and the words and tone of its status at the row's end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub detail: Option<String>,
    pub state: Option<(Tone, String)>,
}

impl View {
    fn table(&mut self, rows: Vec<TableRow>) {
        self.parts.extend(table(rows, None));
    }

    fn readable_parts(&mut self) {
        let head = self.head.as_ref();
        self.parts.retain_mut(|part| match part {
            Part::Table { rows, refusal } => {
                rows.retain(|row| {
                    let value = row.text.trim();
                    head.is_none_or(|head| {
                        value != head.title.trim()
                            && head.beside.as_deref().map(str::trim) != Some(value)
                    })
                });
                for row in rows.iter_mut() {
                    // A literal string can start with a bracket without being structured data.
                    if row.text.trim_start().starts_with(['[', '{']) {
                        row.text = format!("“{}”", row.text);
                    }
                }
                !rows.is_empty() || refusal.is_some()
            }
            Part::Facts(facts) => !facts.is_empty(),
            Part::Rows(rows) => !rows.is_empty(),
            _ => true,
        });
    }

    fn add_pictures(&mut self, at: usize, media: &[transcript::ToolFile]) {
        if !media.iter().any(is_attachment) {
            return;
        }
        let named = self
            .parts
            .iter()
            .filter_map(|part| part.picture()?.sha256.as_deref())
            .collect::<HashSet<_>>();
        let extra: Vec<_> = attached_pictures(media)
            .filter(|file| file.sha256.as_deref().is_some_and(|id| !named.contains(id)))
            .map(Part::AttachedPicture)
            .collect();
        self.parts.splice(at..at, extra);
    }

    fn first_output(&self, tool: &str) -> usize {
        // The submitted report displays its input as a document. Only the
        // receipt at the end comes from the tool's answer.
        if tool == "submit_result" {
            return self
                .parts
                .iter()
                .rposition(|part| matches!(part, Part::Caption { label, .. } if label == "Output"))
                .unwrap_or(self.parts.len());
        }
        self.parts
            .iter()
            .enumerate()
            .find_map(|(at, part)| {
                if !matches!(
                    part,
                    Part::Output { .. }
                        | Part::Words { .. }
                        | Part::Lines { .. }
                        | Part::LinesAt { .. }
                        | Part::Matches(_)
                        | Part::SourceMatches(_)
                        | Part::Changes(_)
                ) {
                    return None;
                }
                match at.checked_sub(1).and_then(|at| self.parts.get(at)) {
                    Some(Part::Caption { label, .. })
                        if matches!(label.as_str(), "INPUT" | "COMMAND") =>
                    {
                        None
                    }
                    Some(Part::Caption { label, .. })
                        if tool == "codemode" && label == "Program" =>
                    {
                        None
                    }
                    Some(Part::Caption { .. }) => Some(at - 1),
                    _ => Some(at),
                }
            })
            .unwrap_or(self.parts.len())
    }

    /// Copy the view in reading order, without repeating the text copied by a caption.
    pub fn copy_text(&self) -> Option<String> {
        let text = self
            .parts
            .iter()
            .map(Part::body_text)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        (!text.is_empty()).then_some(text)
    }
}

impl Part {
    pub fn picture(&self) -> Option<&StoredFile> {
        match self {
            Self::Picture(file) | Self::AttachedPicture(file) => Some(file),
            _ => None,
        }
    }

    pub fn state(kind: StateKind, words: impl Into<String>, beside: Option<String>) -> Self {
        Self::State {
            kind,
            words: words.into(),
            beside,
        }
    }

    /// Keep all the words even when the card starts folded.
    pub fn words(text: impl Into<String>) -> Self {
        let text = text.into();
        let fold = WordsFold::for_text(&text);
        Self::Words { text, fold }
    }

    /// Words that identify a part even when it holds no text or rows.
    pub fn speak(&self) -> String {
        if let Self::AttachedPicture(file) = self {
            return file.name.clone();
        }
        let body = self.body_text();
        if !body.trim().is_empty() {
            return body;
        }
        match self {
            Self::Caption { .. } => "Section",
            Self::Output { .. } => "Output",
            Self::Facts(_) => "Facts",
            Self::Outcome(_) => "Outcome",
            Self::Table { .. } => "Table of facts",
            Self::State { .. } => "Status",
            Self::Hint { .. } => "Note",
            Self::Lines { .. } | Self::LinesAt { .. } => "File lines",
            Self::Matches(_) | Self::SourceMatches(_) => "Matches",
            Self::Changes(_) => "Changes",
            Self::Picture(_) | Self::AttachedPicture(_) => "Picture",
            Self::Words { .. } => "Words",
            Self::Parties { .. } => "Parties",
            Self::Rows(_) => "Rows",
        }
        .into()
    }

    /// Exact text for a caption's Copy button, or this part's own text.
    pub fn copy_text(&self) -> String {
        match self {
            Self::Caption {
                copies: Some(text), ..
            } => text.clone(),
            _ => self.body_text(),
        }
    }

    fn body_text(&self) -> String {
        match self {
            Self::Caption { label, facts, .. } => join(std::iter::once(label).chain(facts), " · "),
            Self::Output { text, .. } | Self::Words { text, .. } | Self::Hint { text, .. } => {
                text.clone()
            }
            Self::Facts(facts) => facts
                .iter()
                .map(Fact::words)
                .collect::<Vec<_>>()
                .join(" · "),
            Self::Outcome(outcome) => outcome.label.to_string(),
            Self::Table { rows, refusal } => refusal
                .iter()
                .map(|reason| join(std::iter::once(&reason.title).chain(&reason.detail), "\n"))
                .chain(rows.iter().map(|row| {
                    let fact = format!("{}: {}", row.name, row.text);
                    join(std::iter::once(&fact).chain(&row.code), " · ")
                }))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::State { words, beside, .. } => join(std::iter::once(words).chain(beside), " · "),
            Self::Lines {
                path,
                first,
                lines,
                more,
                ..
            } => std::iter::once(path.clone())
                .chain(lines.iter().enumerate().map(|(i, text)| {
                    // A document is copied as its own text. The numbers in
                    // front would make its headings and tables plain lines.
                    if read_file::is_markdown(path) {
                        text.clone()
                    } else {
                        format!("{} {text}", first.saturating_add(i as u64))
                    }
                }))
                .chain(more.iter().cloned())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::LinesAt {
                path,
                label,
                rows,
                more,
            } => std::iter::once(path.clone())
                .chain(std::iter::once(label.clone()))
                .chain(
                    rows.iter()
                        .map(|(number, text)| format!("{number}: {text}")),
                )
                .chain(more.iter().cloned())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Matches(files) => files
                .iter()
                .flat_map(|file| {
                    std::iter::once(file.path.clone()).chain(
                        file.lines
                            .iter()
                            .map(|line| format!("{} {}", line.number, line.text)),
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::SourceMatches(sources) => sources
                .iter()
                .flat_map(|source| {
                    std::iter::once(join(
                        std::iter::once(&source.name).chain(&source.detail),
                        " · ",
                    ))
                    .chain(source.lines.iter().map(|line| line.text.clone()))
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Changes(changes) => changes
                .iter()
                .flat_map(|change| {
                    std::iter::once(change.path.clone()).chain(change.hunks.iter().flat_map(
                        |hunk| {
                            hunk.hunk
                                .lines
                                .iter()
                                .map(|line| match line {
                                    DiffLine::Same { text, .. } => format!(" {text}"),
                                    DiffLine::Added { text, .. } => format!("+{text}"),
                                    DiffLine::Removed { text, .. } => format!("-{text}"),
                                })
                                .chain(hunk.plain.iter().map(|line| line.text.clone()))
                        },
                    ))
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Picture(file) => join(std::iter::once(&file.name).chain(&file.detail), " · "),
            Self::AttachedPicture(_) => String::new(),
            Self::Parties { from, to, note } => {
                [join(std::iter::once(from), ""), join(to, ", ")]
                    .into_iter()
                    .filter(|text| !text.is_empty())
                    .collect::<Vec<_>>()
                    .join(" to ")
                    + &note
                        .as_ref()
                        .map_or_else(String::new, |text| format!("\n{text}"))
            }
            Self::Rows(rows) => rows
                .iter()
                .map(|row| {
                    join(
                        std::iter::once(&row.label)
                            .chain(&row.detail)
                            .chain(row.state.iter().map(|(_, words)| words)),
                        " · ",
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

pub(in crate::panes::call_view) fn field(name: &str, text: impl Into<String>) -> TableRow {
    TableRow {
        name: name.into(),
        text: text.into(),
        code: None,
    }
}

/// Only fields named by the adapter can appear in a request's fact table.
fn fields(input: &Map<String, Value>, labels: &[(&str, &str)], skip: &[&str]) -> Vec<TableRow> {
    input
        .iter()
        .filter(|(key, _)| !skip.contains(&key.as_str()))
        .filter_map(|(key, value)| {
            let (_, label) = labels.iter().find(|(name, _)| *name == key)?;
            Some(field(label, table_value(value)?))
        })
        .collect()
}

fn table_value(value: &Value) -> Option<String> {
    fn scalar(value: &Value) -> Option<String> {
        match value {
            Value::String(text) => Some(text.clone()),
            Value::Bool(flag) => Some(if *flag { "Yes" } else { "No" }.into()),
            Value::Number(number) => Some(number.to_string()),
            _ => None,
        }
    }
    let text = if let Some(items) = value.as_array() {
        items
            .iter()
            .map(scalar)
            .collect::<Option<Vec<_>>>()?
            .into_iter()
            .filter(|item| !item.trim().is_empty())
            .collect::<Vec<_>>()
            .join(", ")
    } else {
        scalar(value)?
    };
    (!text.trim().is_empty()).then_some(text)
}

pub(in crate::panes::call_view) fn table(
    rows: Vec<TableRow>,
    refusal: Option<Refusal>,
) -> Option<Part> {
    table_with_labels(rows, refusal, |name| {
        name.starts_with(char::is_uppercase) && !name.contains('_')
    })
}

fn table_with_labels(
    mut rows: Vec<TableRow>,
    refusal: Option<Refusal>,
    keep_label: impl Fn(&str) -> bool,
) -> Option<Part> {
    rows.retain(|row| keep_label(&row.name) && !row.text.trim().is_empty());
    (!rows.is_empty() || refusal.is_some()).then_some(Part::Table { rows, refusal })
}

impl Fact {
    pub fn words(&self) -> String {
        match &self.label {
            Some(label) => format!("{label}: {}", self.text),
            None => self.text.clone(),
        }
    }
}

fn join<'a>(words: impl IntoIterator<Item = &'a String>, separator: &str) -> String {
    words
        .into_iter()
        .filter(|word| !word.trim().is_empty())
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(separator)
}

/// The held values a tool adapter can use, without opening another read.
pub struct Call<'a> {
    pub part: &'a transcript::Part,
    /// The caller's display name, when the dialog already knows it.
    pub author: Option<&'a str>,
    pub raw: &'a Raw,
    pub record: Option<&'a Record>,
    pub detail: Option<&'a Value>,
    /// Whether the call still runs, by the chat's list: its part can't tell a
    /// call that runs from one whose end nobody recorded.
    pub runs: bool,
    /// The dialog's head counts by the second how long it has run. Nothing else
    /// on the page says it then: by the page's clock, which goes by the minute,
    /// it would be another number.
    pub counted: bool,
    pub now: u64,
    pub zone: crate::clock::Zone,
    /// Whether the dialog is still reading the whole call: its full input
    /// and result, which a chat's own copy can shorten or leave out. While
    /// it is, a tool with a view of its own builds nothing from the shorter
    /// copy ([`Body::Reading`]).
    pub reading_whole: bool,
    /// Whether the reads that say if the call has a provider's page, and
    /// what the page shows, are still due. Until they have all answered,
    /// the call's plain fields could be drawn and then replaced by the page,
    /// so neither is drawn ([`Body::Reading`]).
    pub page_reading: bool,
    /// The name the window shows for an Alfonso, given the id a call names
    /// it by, when the window knows that Alfonso. A view's title says the
    /// name where its call holds only the id.
    pub name_of: &'a dyn Fn(&str) -> Option<String>,
}

/// What a running call's view says of it, given when it started, if known:
/// "Running since 17:26.", with the day before the time when the call
/// started on a day before `now`'s, as one left running overnight did.
pub(crate) fn running_since(start: Option<u64>, now: u64, zone: crate::clock::Zone) -> String {
    match (
        start.and_then(|ms| i64::try_from(ms).ok()),
        i64::try_from(now),
    ) {
        (Some(start), Ok(now)) => format!(
            "Running since {}.",
            crate::model::written_at(start, now, zone)
        ),
        _ => "Running.".into(),
    }
}

/// The selected View body; a provider's page retains its own tree and slot rendering.
#[derive(Debug, PartialEq, Eq)]
pub enum Body {
    Built(View),
    Page(Tree, Vec<Slot>),
    /// The call's tool has a view of its own, but the dialog holds only part
    /// of the call while the whole call is still being read; or the call's
    /// provider page may yet be drawn, and its reads haven't all answered. A
    /// view built now would be drawn and then replaced by the one built
    /// after, so nothing is built until what decides the view is held.
    Reading,
    Nothing,
}

type Adapter = fn(&Call<'_>) -> Option<View>;

pub fn is_codemode(tool: &str) -> bool {
    crate::tool_label::unqualified(tool) == "codemode"
}

const ADAPTERS: &[(&str, Adapter)] = &[
    ("bash", aft::command),
    ("bash_status", aft::status),
    ("bash_watch", aft::watch),
    ("bash_kill", aft::kill),
    ("bash_write", aft::write_input),
    ("read", aft::read),
    ("grep", aft::grep),
    ("aft_search", aft::ranked_search),
    ("ast_grep_search", aft::ast_search),
    ("glob", aft::glob),
    ("aft_outline", aft::outline),
    ("aft_zoom", aft::zoom),
    ("aft_callgraph", aft::callgraph),
    ("aft_inspect", aft::inspect),
    ("aft_conflicts", aft::conflicts),
    ("aft_import", aft::import),
    ("aft_safety", aft::safety),
    ("aft_delete", aft::delete),
    ("aft_move", aft::move_file),
    ("board", prefrontal::board),
    ("work", prefrontal::work),
    ("submit_result", submitted::view),
    ("sidekick", prefrontal::sidekick),
    ("ask", prefrontal::ask),
    ("notify", prefrontal::notify),
    ("athena", prefrontal::athena),
    ("athena_view", prefrontal::athena_view),
    ("review", prefrontal::review),
    ("peer_send", prefrontal::peer_send),
    ("peer_inbox", prefrontal::peer_inbox),
    ("peer_list", prefrontal::peer_list),
    ("inbox", prefrontal::inbox),
    ("room", prefrontal::room),
    ("room_wait", prefrontal::room_wait),
    ("knowhow", prefrontal::knowhow),
    ("ctx_search", archive::search),
    ("ctx_expand", archive::expand),
    ("ctx_memory", archive::memory),
    ("ctx_note", archive::note),
    ("ctx_reduce", archive::reduce),
    ("codemode", other::codemode),
    ("flow", other::flow),
    ("web_search", other::web_search),
    ("code_search", other::code_search),
    ("browser_use", other::browser),
    ("computer_use", other::computer),
];

/// A provider page takes precedence for newer parts and declined controls.
/// Otherwise prefer an adapter, the drawable page, then the plain fields.
/// Nothing is chosen while the reads that decide the page are still due.
pub fn choose(call: &Call<'_>, page: impl FnOnce() -> Option<(Tree, Vec<Slot>)>) -> Body {
    choose_with_shell(call, None, page)
}

/// A shell's live row is held only by its open reader, never by the chat.
pub fn choose_with_shell(
    call: &Call<'_>,
    shell: Option<aft::ShellRow<'_>>,
    page: impl FnOnce() -> Option<(Tree, Vec<Slot>)>,
) -> Body {
    let transcript::Part::Tool { tool, media, .. } = call.part else {
        return Body::Nothing;
    };
    let name = crate::tool_label::view_key(crate::tool_label::unqualified(tool));
    let adapter = ADAPTERS
        .iter()
        .find_map(|(key, adapt)| (*key == name).then_some(adapt));
    // An adapter given a shortened input, or no result, gives up or builds
    // a lesser view, and the call's plain fields or its provider's page
    // would stand in until the whole call arrived and the adapter's view
    // replaced them. Waiting keeps the first view drawn the one that stays.
    if (adapter.is_some() || aft::is_bash(tool)) && call.reading_whole && partial(call) {
        return Body::Reading;
    }
    // Until the page's reads have answered, a page holding a newer part
    // could still replace an adapter's view, so neither is drawn yet.
    if call.page_reading {
        return Body::Reading;
    }
    let page = match page() {
        Some((tree, slots))
            if super::call_dialog::page::has_new_parts(&tree)
                || other::declined_control(name, call) =>
        {
            return Body::Page(tree, slots);
        }
        page => page,
    };
    let view = if aft::is_bash(tool) {
        aft::command_with_shell(call, shell)
    } else {
        adapter.and_then(|adapt| adapt(call)).map(|mut view| {
            if let Some(shell) = shell
                .and_then(aft::ShellRow::held)
                .filter(|_| aft::is_shell_task_tool(tool))
            {
                aft::show_task_output(call, shell, &mut view);
            }
            view
        })
    };
    if let Some(mut view) = view {
        view.readable_parts();
        view.add_pictures(view.first_output(name), media);
        return Body::Built(view);
    }
    if let Some((tree, slots)) = page {
        return Body::Page(tree, slots);
    }
    if call.reading_whole && partial(call) {
        return Body::Reading;
    }
    plain(call.raw, media).map_or(Body::Nothing, Body::Built)
}

/// Whether the dialog holds less than the whole call: its input was
/// shortened or is missing, or the call has ended and its result is missing
/// or cut short. A running call has no result yet to be missing, and a
/// result can be pictures alone.
fn partial(call: &Call<'_>) -> bool {
    let (input, output) = (&call.raw.input, &call.raw.output);
    let transcript::Part::Tool { media, .. } = call.part else {
        return false;
    };
    let running = call.runs;
    let result_missing = match &output.value {
        None => media.is_empty(),
        Some(text) => output.shortened || output.bytes.is_some_and(|n| n > text.len() as u64),
    };
    input.value.is_none() || input.shortened || !running && result_missing
}

fn plain(raw: &Raw, media: &[transcript::ToolFile]) -> Option<View> {
    let mut parts = Vec::new();
    if let Some(input) = &raw.input.value {
        if let Ok(Value::Object(fields)) = from_str::<Value>(input) {
            plain_fields(&mut parts, fields);
            if parts.is_empty() {
                output(
                    &mut parts,
                    "INPUT".into(),
                    input.clone(),
                    Format::Json,
                    Fold::OUTPUT,
                    Vec::new(),
                );
            }
        } else {
            output(
                &mut parts,
                "INPUT".into(),
                input.clone(),
                Format::Json,
                Fold::OUTPUT,
                Vec::new(),
            );
        }
    }
    let first_output = parts.len();
    if let Some(result) = &raw.output.value {
        let laid = LaidOut::new(result);
        output(
            &mut parts,
            "OUTPUT".into(),
            result.clone(),
            Format::Json,
            Fold::OUTPUT,
            vec![line_count(&laid.text)],
        );
    }
    let mut view = View {
        parts,
        ..View::default()
    };
    view.add_pictures(first_output, media);
    (!view.parts.is_empty()).then_some(view)
}

fn plain_fields(parts: &mut Vec<Part>, fields: impl IntoIterator<Item = (String, Value)>) {
    let mut facts = Vec::new();
    let mut cards = Vec::new();
    for (label, value) in fields {
        let text = value
            .as_str()
            .map_or_else(|| value.to_string(), str::to_owned);
        // Only scalar values that fit on a short, single line are facts.
        // Objects and arrays need their own card even when compact.
        if !value.is_array() && !value.is_object() && short_fact(&label, &text) {
            facts.push(Fact {
                icon: None,
                label: Some(label),
                text,
                copies: None,
            });
        } else {
            let format = if value.is_array() || value.is_object() {
                Format::Json
            } else {
                Format::Literal
            };
            output(&mut cards, label, text, format, Fold::OUTPUT, Vec::new());
        }
    }
    if !facts.is_empty() {
        parts.push(Part::Facts(facts));
    }
    parts.extend(cards);
}

fn short_fact(label: &str, text: &str) -> bool {
    !label.contains(['\r', '\n'])
        && !text.contains(['\r', '\n'])
        && label.chars().count() + text.chars().count() <= 48
}

pub(super) fn line_count(text: &str) -> String {
    let count = text.lines().count();
    format!("{count} {}", if count == 1 { "line" } else { "lines" })
}

pub(super) fn output(
    parts: &mut Vec<Part>,
    label: String,
    text: String,
    format: Format,
    fold: Fold,
    facts: Vec<String>,
) {
    parts.push(Part::Caption {
        label,
        facts,
        copies: Some(text.clone()),
    });
    parts.push(Part::Output { text, fold, format });
}

#[cfg(test)]
mod tests;
