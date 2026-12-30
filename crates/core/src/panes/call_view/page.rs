//! A provider's evaluated page lowered to the dialog's own parts. The one
//! projection here is what the View draws for each newer catalog component,
//! what its Copy and a screen reader take, which pictures it reads, which
//! controls it offers and whether the page can be drawn at all.
//!
//! Older page components keep their tree paths and are drawn from the tree
//! as before; the projection lists only the newer ones, each at its path.

use std::ops::Range;

use super::{Part, PicturePlace, PictureSelection, Row, StoredFile, WordsFold};
use crate::panes::call_dialog::{
    hunk::{SuppliedHunk, hunk_lines},
    page::{ShellOutput, Tree},
};
use crate::wire::{tool_display::Slot, transcript::ToolFile};

mod lower;
mod words;

pub use words::{Destination, repeats_title, room};

/// What a page that shows nothing says instead.
pub const NO_DETAILS: &str = "No details to show.";
/// What a picture says while it is read.
pub const PICTURE_LOADING: &str = "Loading picture…";
/// What a picture the call did not return, or one that can't be read, says.
pub const PICTURE_UNAVAILABLE: &str = "Picture unavailable.";
/// What an output holding no text says.
pub const NO_OUTPUT: &str = "No output is held for this call.";
/// The label that sets a command's error stream apart.
pub const STANDARD_ERROR: &str = "Standard error";

/// What the projection takes from the dialog besides the tree.
pub struct Page<'a> {
    /// The selected dialog head's title, whole and before decoration. A
    /// fact whose value only repeats it is left out.
    pub title: Option<&'a str>,
    /// The pictures the selected call itself returned. A picture on the
    /// page shows only one of these.
    pub media: &'a [ToolFile],
    /// The live output of a shell the dialog follows. Where a ShellOutput
    /// has it, its content is neither shown nor read.
    pub shell: &'a dyn Fn(ShellOutput<'_>) -> Option<String>,
}

impl Page<'static> {
    /// A page with no title, no pictures and no followed shell: enough to
    /// say whether a tree can be projected at all.
    pub fn detached() -> Self {
        Self {
            title: None,
            media: &[],
            shell: &follows_none,
        }
    }
}

fn follows_none(_: ShellOutput<'_>) -> Option<String> {
    None
}

/// One block of a page as the dialog shows it: a part the dialog already
/// draws for a built view, or one carrying what those parts can't.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PagePart {
    /// A part drawn as it is for a built view.
    Native(Part),
    /// What a command printed, stdout before stderr, each with the gap the
    /// service left between its start and its end.
    Output {
        streams: Vec<OutputStream>,
        running: bool,
    },
    /// Changed files in the page's order, each with how it changed and only
    /// the line numbers the page supplied.
    FileChanges(Vec<FileChange>),
    /// Numbered lines of one file, which may not be next to each other.
    Lines(NumberedLines),
    /// Search results in groups, a line numbered only when its number is
    /// given, with the count of matches shown when the page gives one.
    Matches {
        groups: Vec<MatchGroup>,
        count: Option<String>,
    },
    /// A list in which a row may open something.
    Rows(Vec<PageRow>),
    /// Who wrote to whom, by agent id, and the room for a post.
    Parties {
        from: String,
        to: Vec<String>,
        room: Option<String>,
        note: Option<String>,
    },
    /// A long text that isn't Markdown, kept to its start until shown in
    /// full; its Copy always takes all of it.
    Text {
        text: String,
        fold: Option<WordsFold>,
    },
}

/// One stream a command printed. Without an end, `start` is the whole
/// stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutputStream {
    /// The error stream, drawn apart below [`STANDARD_ERROR`].
    pub error: bool,
    pub start: String,
    /// What the service left out between the start and the end, in words.
    /// It can't be opened: the app never held it.
    pub gap: Option<String>,
    pub end: Option<String>,
}

/// One changed file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileChange {
    pub path: String,
    pub change: ChangeKind,
    pub hunks: Vec<SuppliedHunk>,
}

/// How a file changed as a whole.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Edit,
    New,
    Delete,
    /// Moved from its earlier path, when the page gives it.
    Move(Option<String>),
}

/// Numbered lines with the words above them and the text Copy takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NumberedLines {
    pub path: String,
    /// Which lines these are, such as "Lines 40–42 of 65".
    pub label: Option<String>,
    pub rows: Vec<(u64, String)>,
    /// The text exactly as the page gave it, or each line with its number.
    pub copies: String,
}

/// A group of matches: a file, a memory, a message, a commit or a note.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct MatchGroup {
    pub title: String,
    pub subtitle: Option<String>,
    pub open: Option<Destination>,
    pub lines: Vec<FoundLine>,
}

/// One line a search found, with what matched as UTF-8 byte ranges. A line
/// found by meaning alone has no range.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FoundLine {
    pub number: Option<u64>,
    pub text: String,
    pub spans: Vec<Range<usize>>,
    pub cut: bool,
}

/// A list row and what it opens, when the app can open it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRow {
    pub row: Row,
    pub open: Option<Destination>,
    pub line: Option<u64>,
}

/// Something on the page a key or a pointer can act on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Control {
    /// A link, row or group that opens what it names.
    Open(Destination),
    /// The control that shows the whole of a folded text.
    ShowAll,
}

/// A newer component at its tree path and the parts it shows; none when
/// everything in it is left out, so it takes no room and says nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageBlock {
    pub path: Vec<usize>,
    pub parts: Vec<PagePart>,
}

/// The newer components of a page, lowered, in reading order. Only the
/// branch the dialog shows counts: the content of a ShellOutput whose live
/// output replaces it is checked but neither lowered nor read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageParts {
    pub blocks: Vec<PageBlock>,
    /// Each followed shell's live output, at the path of its ShellOutput.
    pub live: Vec<(Vec<usize>, String)>,
    /// Where returned pictures not named by the page go; `None` means after the last block.
    pub attachments_before: Option<Vec<usize>>,
    pub attachments: Vec<StoredFile>,
    /// Every control shown, at the path of the node it belongs to, in
    /// reading order.
    pub controls: Vec<(Vec<usize>, Control)>,
    /// Whether every block of the page is left out, so the View says only
    /// [`NO_DETAILS`].
    pub nothing: bool,
}

/// Why a page can't be drawn from its parts. The whole page falls back to
/// the call's own view; it is never drawn with a part missing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unrepresentable {
    pub path: Vec<usize>,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// A component this app doesn't know.
    UnknownComponent(String),
    /// Markdown, or a marker of an error, where the page can't hold it.
    UnknownNode,
    /// A `Fact` anywhere but directly inside `Facts`.
    FactOutsideFacts,
    /// A child inside a component that takes none, or anything but a
    /// `Fact` inside `Facts`.
    UnexpectedChild(String),
    /// A required property missing.
    Missing(&'static str),
    /// A property of the wrong type or outside its values.
    Invalid(&'static str),
    /// A hunk that is not a record holding a list of lines.
    BadHunk,
    /// A file change other than edit, new, delete or move.
    BadChange,
    /// An earlier path on a file that wasn't moved.
    FromWithoutMove,
    /// A line number or count that is negative or not whole.
    BadNumber(&'static str),
    /// An output stream named other than out or err.
    BadStream,
    /// The same output stream twice.
    DuplicateStream,
}

/// Lower every newer component of `tree`, or say why the page can't be
/// drawn from its parts.
pub fn project(tree: &Tree, page: &Page<'_>) -> Result<PageParts, Unrepresentable> {
    lower::project(tree, page)
}

/// Older pages only need the projection if a returned picture has to be placed.
pub fn needs_projection(tree: &Tree, media: &[ToolFile]) -> bool {
    crate::panes::call_dialog::page::has_new_parts(tree) || media.iter().any(super::is_attachment)
}

/// Whether the whole of `tree` can be drawn: every node is one the page
/// draws from the tree or lowers to parts, and each lowered one is valid.
/// It depends on the tree alone.
pub fn complete(tree: &Tree) -> bool {
    project(tree, &Page::detached()).is_ok()
}

/// Which pictures a page shows, and how many past the limit it doesn't.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PagePictures {
    /// The pictures to read, by digest, each once, at most
    /// [`super::PICTURE_READ_LIMIT`].
    pub reads: Vec<String>,
    /// Each named picture drawn with its picture, by block and part index.
    pub drawn: Vec<(usize, usize)>,
    /// Repeated named pictures have no frame or details after their first occurrence.
    pub hidden: Vec<(usize, usize)>,
    /// The displayed pictures from `PageParts::attachments`, in media order.
    pub attached: Vec<usize>,
    /// Different pictures beyond the limit, including unnamed attachments.
    pub not_shown: usize,
}

impl PageParts {
    /// The parts of the newer component at `path`, if it is shown.
    pub fn block(&self, path: &[usize]) -> Option<&[PagePart]> {
        self.blocks
            .iter()
            .find(|block| block.path == path)
            .map(|block| block.parts.as_slice())
    }

    /// The live output that replaces the ShellOutput at `path`.
    pub fn live_output(&self, path: &[usize]) -> Option<&str> {
        self.live
            .iter()
            .find(|(at, _)| at == path)
            .map(|(_, text)| text.as_str())
    }

    /// What the block at `path` gives Copy (`copying`) or a screen reader,
    /// one entry for each part that has words.
    pub(crate) fn block_words(&self, path: &[usize], copying: bool) -> Vec<String> {
        self.block(path)
            .unwrap_or_default()
            .iter()
            .map(|part| {
                if copying {
                    part.copy_text()
                } else {
                    part.speak()
                }
            })
            .filter(|text| !text.is_empty())
            .collect()
    }

    /// The page's Copy: every block shown, in reading order, each exactly
    /// as given. A page that shows nothing has no Copy.
    pub fn copy_text(&self, tree: &Tree, waiting: &[Slot], now_ms: u64) -> Option<String> {
        if self.nothing {
            return None;
        }
        let parts =
            crate::panes::call_dialog::page::lowered_words(tree, self, waiting, now_ms, true);
        (!parts.is_empty()).then(|| parts.join("\n"))
    }

    /// What a screen reader hears for the page, one entry for each block
    /// shown, in reading order. A page that shows nothing says so.
    pub fn speech(&self, tree: &Tree, waiting: &[Slot], now_ms: u64) -> Vec<String> {
        if self.nothing {
            return vec![NO_DETAILS.into()];
        }
        crate::panes::call_dialog::page::lowered_words(tree, self, waiting, now_ms, false)
    }

    /// Named pictures keep their places and claim the budget before unnamed ones.
    pub fn pictures(&self) -> PagePictures {
        let mut pictures = PagePictures::default();
        let mut selection = PictureSelection::default();
        for (at, block) in self.blocks.iter().enumerate() {
            for (index, part) in block.parts.iter().enumerate() {
                let PagePart::Native(Part::Picture(file)) = part else {
                    continue;
                };
                let Some(digest) = file.sha256.as_deref() else {
                    continue;
                };
                match selection.take(Some(digest)) {
                    PicturePlace::Frame => {
                        pictures.reads.push(digest.to_owned());
                        pictures.drawn.push((at, index));
                    }
                    PicturePlace::Duplicate => pictures.hidden.push((at, index)),
                    PicturePlace::OverLimit => {}
                }
            }
        }
        for (index, file) in self.attachments.iter().enumerate() {
            if let Some(digest) = file.sha256.as_deref()
                && matches!(selection.take(Some(digest)), PicturePlace::Frame)
            {
                pictures.reads.push(digest.to_owned());
                pictures.attached.push(index);
            }
        }
        pictures.not_shown = selection.not_shown;
        pictures
    }
}

impl PagePart {
    /// The text Copy takes: the catalog's text form for the component,
    /// with every payload exactly as given.
    pub fn copy_text(&self) -> String {
        match self {
            Self::Native(part) => part.body_text(),
            _ => self.text(),
        }
    }

    /// What a screen reader hears, even for a part with no text.
    pub fn speak(&self) -> String {
        if let Self::Native(part) = self {
            return part.speak();
        }
        let text = self.text();
        if !text.trim().is_empty() {
            return text;
        }
        match self {
            Self::Native(_) | Self::Text { .. } => "Words",
            Self::Output { .. } => "Output",
            Self::FileChanges(_) => "Changes",
            Self::Lines(_) => "File lines",
            Self::Matches { .. } => "Matches",
            Self::Rows(_) => "Rows",
            Self::Parties { .. } => "Parties",
        }
        .into()
    }

    fn text(&self) -> String {
        match self {
            Self::Native(part) => part.body_text(),
            Self::Output { streams, .. } => words::streams_text(streams),
            Self::FileChanges(files) => files
                .iter()
                .flat_map(|file| {
                    std::iter::once(file.path.clone())
                        .chain(file.head())
                        .chain(file.hunks.iter().flat_map(|hunk| hunk_lines(&hunk.hunk)))
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Lines(lines) => lines.copies.clone(),
            Self::Matches { groups, count } => groups
                .iter()
                .flat_map(|group| {
                    let mut title = group.title.clone();
                    if let Some(subtitle) = &group.subtitle {
                        title = format!("{title} · {subtitle}");
                    }
                    std::iter::once(title).chain(group.lines.iter().map(|line| match line.number {
                        Some(number) => format!("{number} {}", line.text),
                        None => line.text.clone(),
                    }))
                })
                .chain(count.iter().cloned())
                .collect::<Vec<_>>()
                .join("\n"),
            Self::Rows(rows) => {
                Part::Rows(rows.iter().map(|row| row.row.clone()).collect()).body_text()
            }
            Self::Parties {
                from,
                to,
                room,
                note,
            } => {
                let mut lines = vec![if to.is_empty() {
                    from.clone()
                } else {
                    format!("{from} to {}", to.join(", "))
                }];
                lines.extend(room.iter().map(|room| words::room(room)));
                lines.extend(note.iter().cloned());
                lines.join("\n")
            }
            Self::Text { text, .. } => text.clone(),
        }
    }
}

impl FileChange {
    /// The words in the file's head beside its name: how a new, deleted or
    /// moved file changed, and "Edited file" for an edit with no changed
    /// lines to show.
    pub fn head(&self) -> Option<String> {
        match &self.change {
            ChangeKind::New => Some("New file".into()),
            ChangeKind::Delete => Some("Deleted file".into()),
            ChangeKind::Move(Some(from)) => Some(format!("Moved from {from}")),
            ChangeKind::Move(None) => Some("Moved file".into()),
            ChangeKind::Edit => self.hunks.is_empty().then(|| "Edited file".into()),
        }
    }
}

#[cfg(test)]
mod tests;
