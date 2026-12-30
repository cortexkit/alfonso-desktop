//! What the reader shows for a file, artifact or ask attachment, in either app.

pub mod find;
pub mod front_matter;
pub mod line_anchor;
pub mod line_offsets;
mod local_file;
/// Positions and source ranges for links to lines in Markdown.
pub mod markdown_line;
/// Notes on a Markdown document in the reader or beside an ask.
pub mod notes;
pub mod source_rows;
pub use local_file::{LocalFile, cache_copy, local_copy_source, prepare_local_file};

use sha2::{Digest, Sha256};

use crate::history::Document;
use crate::model::{Ask, Attached};
use crate::sizes;
use crate::wire::preview::preview_mime;
pub use crate::wire::preview::{ImageFormat, image_format};
use crate::wire::{
    artifacts::{self, Address, Content},
    files::Failure,
};

/// The dialog's width for an ordinary document, before the window caps it.
pub const WIDTH: f32 = 980.;
/// The configuration file that keeps the reader's chosen width.
pub const LAYOUT_FILE: &str = "reader-dialog.json";

/// The width the person chose for the reader dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ReaderLayout {
    /// The chosen width in points, or none to use the document's width.
    pub width: Option<f32>,
}

impl ReaderLayout {
    /// The width the person chose, or the document's default, within the window.
    pub fn width_for(self, default: f32, viewport: f32) -> f32 {
        super::ask_dialog::width_in(self.width, default, viewport)
    }

    /// Keeps a new width within the bounds shared by the dialogs.
    pub fn with_width(self, width: f32) -> Self {
        Self {
            width: Some(super::ask_dialog::bounded(width)),
        }
    }
}

/// How the reader is displayed in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// A document in its own dialog.
    Standalone,
    /// A document inside another dialog, whose edges control the width.
    Embedded,
}

impl Placement {
    /// Whether the reader has width controls of its own.
    pub fn has_edges(self) -> bool {
        self == Self::Standalone
    }
}

/// The starting width for a document before a saved choice or the window cap.
pub fn default_width(document: &Document) -> f32 {
    match document {
        Document::Changes { .. } => super::changes_view::READER_WIDTH,
        _ => WIDTH,
    }
}

/// The height of the document inside its own dialog.
pub fn dialog_height(viewport: f32) -> f32 {
    (viewport * 0.78).max(320.)
}

/// The width the notes margin takes beside its document.
pub const NOTES_MARGIN: f32 = 320.;
/// The least width the Markdown should have when its notes are beside it.
pub const MIN_MARKDOWN_WIDTH: f32 = 360.;
/// Whether the margin can sit to the right without squeezing its document.
pub fn notes_beside(width: f32) -> bool {
    width - NOTES_MARGIN >= MIN_MARKDOWN_WIDTH
}

/// The instructions that stand in the margin until its first note.
pub const NOTES_HINT: &str = "Select text to add a comment, a question or a suggested change. \
                             Notes stay here as drafts until you send them together.";
/// The footer count before a document has notes.
pub const NO_NOTES: &str = "No notes yet";
/// The button that starts a comment without a selected passage.
pub const COMMENT_WHOLE: &str = "Comment on the whole document";
/// The whole-document comment key, written for the header.
pub const COMMENT_KEY: &str = if cfg!(target_os = "macos") {
    "\u{2325}C"
} else {
    "Alt+C"
};
const SEND_KEY: &str = if cfg!(target_os = "macos") {
    "⌘↩"
} else {
    "Ctrl+Enter"
};
/// The button for sending a document's notes to the agent that wrote it.
pub fn send_notes(addressee: &str) -> String {
    format!("Send notes to {addressee} {SEND_KEY}")
}

/// The name the reader shows before it has read the document.
pub fn name(document: &Document) -> String {
    match document {
        Document::File { path, .. } => path.rsplit(['/', '\\']).next().unwrap_or(path).to_string(),
        // A link to a folder ends in a separator, and no folder view names it.
        Document::Elsewhere { path, .. } => {
            let named = path
                .trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\'])
                .next();
            named.filter(|name| !name.is_empty()).unwrap_or(path).into()
        }
        Document::Artifact { .. } => "Artifact".into(),
        Document::Attachment { title, .. } => title.clone(),
        Document::ChatFile { name, .. } | Document::Held { name, .. } => name.clone(),
        Document::Changes { media } => {
            crate::changes::change_label(media).unwrap_or_else(|| "Changes".into())
        }
    }
}

/// The name and detail line while the reader waits for the document.
pub fn initial_head(document: &Document) -> (String, String) {
    match document {
        Document::File { path, .. } | Document::Elsewhere { path, .. } => {
            (name(document), path.clone())
        }
        Document::Artifact { .. } => (name(document), String::new()),
        Document::Attachment { title, mime, .. } => (
            name(document),
            stored_detail("file", title, mime.as_deref().unwrap_or_default(), None),
        ),
        Document::ChatFile {
            name: title, mime, ..
        } => (
            name(document),
            chat_file_detail(title, mime.as_deref(), None),
        ),
        Document::Held {
            name: title,
            mime,
            bytes,
            known,
        } => {
            let kind = known.unwrap_or_else(|| artifacts::kind_for("file", mime, title));
            // What a person pastes or a thumbnail opens is a picture, often
            // with no name that says so.
            let kind = match kind {
                artifacts::Kind::Other => artifacts::Kind::Image,
                named => named,
            };
            (
                name(document),
                artifacts::kind_detail(kind, Some(bytes.len() as u64)),
            )
        }
        Document::Changes { media } => {
            (crate::changes::title(media), crate::changes::detail(media))
        }
    }
}

/// The detail line of a file read from a path on this computer.
pub fn file_detail(path: &str, bytes: u64) -> String {
    format!("{path} \u{b7} {}", sizes::size(bytes))
}

/// The detail line for a stored file once its kind and size are known.
pub fn stored_detail(kind: &str, title: &str, mime: &str, byte_count: Option<u64>) -> String {
    artifacts::kind_detail(artifacts::kind_for(kind, mime, title), byte_count)
}

/// The original path Copy path uses without reopening the file.
pub fn original_path(document: &Document) -> Option<&str> {
    match document {
        Document::File { path, .. } | Document::Elsewhere { path, .. } => Some(path),
        Document::Attachment { source_path, .. } => source_path.as_deref(),
        _ => None,
    }
}

/// The folder that a relative link in the document's text starts from.
pub fn link_folder(document: &Document) -> Option<String> {
    original_path(document).and_then(crate::links::containing_folder)
}

/// What the reader says in place of the file at `path`, which is on another
/// computer, called `computer` when it has a name to show. A link to a folder
/// ends in a separator.
pub fn elsewhere(path: &str, computer: Option<&str>) -> String {
    let what = if path.ends_with(['/', '\\']) {
        "folder"
    } else {
        "file"
    };
    let computer = computer.unwrap_or("another computer");
    format!("This {what} is on {computer}.")
}
/// Why the reader doesn't show a file that is on another computer, under
/// [`elsewhere`].
pub const ONLY_HERE: &str = "Alfonso can only open files that are on this computer.";

/// The line shown while a file or artifact is being read.
pub const READING: &str = "Reading\u{2026}";
/// The button to read again after a failure that trying again may help.
pub const TRY_AGAIN: &str = "Try again";
/// The detail of an artifact that holds a link instead of file bytes.
pub const LINK: &str = "Link";
/// The control for a stored link that names a web page.
pub const OPEN_IN_BROWSER: &str = "Open in browser";
/// What the reader shows for a video on a system with no page view.
pub const NO_VIDEO: &str = "This video can’t be shown here.";
/// What a stored link says when it names no web page the browser can open.
pub const NOT_WEB: &str = "This link doesn\u{2019}t name a web page.";
/// Whether a stored link names a page the reader offers to open.
pub fn web_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Why a stored file exceeds the reader's size limit.
pub fn too_large(size: u64) -> String {
    format!(
        "This file is {}, too large to show here.",
        sizes::size(size)
    )
}

/// The reason a path read failed, and whether reading it again may help.
pub fn file_failure(failure: Failure) -> (String, bool) {
    let retry = matches!(failure, Failure::KeptChanging | Failure::Other(_));
    (failure.words(), retry)
}

/// The plain source the reader can hold, and the note when it holds only part.
pub fn source_text(bytes: &[u8], line: Option<u32>) -> (String, Option<String>) {
    let text = String::from_utf8_lossy(bytes);
    let total = text.lines().count();
    if total > MAX_LINES {
        let (end, _) = text.match_indices('\n').nth(MAX_LINES - 1).unwrap();
        let kept = &text[..end];
        let note = match line {
            Some(line) if line as usize > MAX_LINES => {
                format!("Showing the first {MAX_LINES} of {total} lines; line {line} is past them.")
            }
            _ => format!("Showing the first {MAX_LINES} of {total} lines."),
        };
        (
            kept.strip_suffix('\r').unwrap_or(kept).to_owned(),
            Some(note),
        )
    } else {
        (text.into_owned(), None)
    }
}

/// Where the source opens, counting its first line as zero for the view.
pub fn source_row(line: Option<u32>) -> Option<u32> {
    line.filter(|line| *line as usize <= MAX_LINES)
        .map(|line| line.saturating_sub(1))
}

/// The most lines the reader keeps for a source file.
const MAX_LINES: usize = 50_000;

/// How far into a file the bytes are checked for a NUL, which marks a file
/// that isn't text.
const SNIFF: usize = 8 * 1024;

/// The line beneath the name of a file sent in a chat.
pub fn chat_file_detail(name: &str, mime: Option<&str>, size: Option<u64>) -> String {
    let kind = artifacts::kind_word(artifacts::kind_for("file", mime.unwrap_or_default(), name));
    match size {
        Some(size) => {
            let size = sizes::size(size).replace(" B", " bytes");
            format!("{kind} \u{b7} {size}")
        }
        None => kind.into(),
    }
}

/// How a document's bytes show.
#[derive(Debug, PartialEq, Eq)]
pub enum Shape {
    /// A picture of the named format.
    Image(ImageFormat),
    /// Markdown, which can be read formatted or as numbered source.
    Markdown,
    /// Source text with numbered lines.
    Source,
    /// A video, of the type it plays as.
    Video(String),
    /// A PDF, shown as pictures of its pages ([`crate::panes::pdf`]).
    Pdf,
    /// Why it can't be shown here.
    Unknown(String),
}

/// A stored file's description can name a PDF even when the byte read only
/// says “binary”. Keep that distinction on Back as well. This decides the
/// preview only: it never changes the name or type passed to another app.
pub fn reader_shape(
    document: &Document,
    title: &str,
    described: Option<&str>,
    mime: Option<&str>,
    bytes: &[u8],
) -> Shape {
    let declared = match document {
        Document::Held {
            known: Some(artifacts::Kind::Pdf),
            ..
        } => return Shape::Pdf,
        Document::Attachment { mime, .. } | Document::ChatFile { mime, .. } => mime.as_deref(),
        Document::Artifact { .. } => described,
        Document::File { path, .. } => return shape(path, mime, bytes),
        _ => None,
    };
    shape(title, preview_mime(mime, declared), bytes)
}

/// How bytes named `name`, of type `mime` when known, can be read. For Markdown,
/// [`markdown_line`] decides whether a linked line can be shown formatted.
pub fn shape(name: &str, mime: Option<&str>, bytes: &[u8]) -> Shape {
    shape_of(name, mime, bytes, false)
}

/// A grep line can prove that the file was read as text with replacement
/// characters. Keep that representation without treating a binary as text.
pub fn call_file_shape(name: &str, bytes: &[u8], expects_replacement: bool) -> Shape {
    shape_of(name, None, bytes, expects_replacement)
}

fn shape_of(name: &str, mime: Option<&str>, bytes: &[u8], lossy: bool) -> Shape {
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = mime
        .map(|m| {
            m.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
        .unwrap_or_default();
    if let Some(format) = image_format(&mime, name) {
        return Shape::Image(format);
    }
    if extension == "pdf" || mime == "application/pdf" {
        return Shape::Pdf;
    }
    if let Some(video) = crate::wire::page::video_type(name, Some(&mime)) {
        return Shape::Video(video);
    }
    if bytes[..bytes.len().min(SNIFF)].contains(&0) || !lossy && std::str::from_utf8(bytes).is_err()
    {
        return Shape::Unknown(not_text(bytes.len() as u64));
    }
    let markdown = matches!(extension.as_str(), "md" | "markdown")
        || matches!(mime.as_str(), "text/markdown" | "text/x-markdown");
    if markdown {
        Shape::Markdown
    } else {
        Shape::Source
    }
}

pub fn not_text(bytes: u64) -> String {
    let size = sizes::size(bytes);
    format!("This file, {size}, isn\u{2019}t text this app can show.")
}

/// The highlighting a code editor gives a file named `name`.
pub fn language(name: &str) -> &'static str {
    match name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
        .as_str()
    {
        "rs" => "rust",
        "swift" => "swift",
        "ts" => "typescript",
        "tsx" => "tsx",
        "js" | "mjs" | "cjs" => "javascript",
        "json" | "ndjson" => "json",
        "py" => "python",
        "go" => "go",
        "md" | "markdown" => "markdown",
        "toml" => "toml",
        "yaml" | "yml" => "yaml",
        "sh" | "bash" | "zsh" => "bash",
        "html" | "htm" => "html",
        "css" => "css",
        "c" | "h" => "c",
        "cpp" | "cc" | "hpp" => "cpp",
        "diff" | "patch" => "diff",
        _ => "text",
    }
}

/// Whether a file named `name`, of type `mime` when known, is an HTML page.
pub fn is_html(name: &str, mime: Option<&str>) -> bool {
    let extension = name
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(extension.as_str(), "html" | "htm")
        || mime.is_some_and(|m| m.split(';').next().unwrap_or("").trim() == "text/html")
}

/// What the reader's file controls do, for a caller outside the reader such
/// as a right-click on an ask's attachment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileCommand {
    /// Lists the apps that can open the file, as the reader's "Open in…".
    OpenIn,
    /// Opens the file in the app the computer normally uses for it.
    OpenInDefaultApp,
    /// Opens an unchanged sibling of the person's working copy.
    OpenOriginal,
    /// Shows the file in its folder.
    ShowInFolder,
    /// Copies the file's path, preferring its original path.
    CopyPath,
    /// Copies the folder containing the file, using the same path as Copy path.
    CopyFolderPath,
}

impl FileCommand {
    /// The words on the reader's button or in its file menu.
    pub const fn label(self) -> &'static str {
        match self {
            Self::OpenIn => "Open in…",
            Self::OpenInDefaultApp => "Open in default app",
            Self::OpenOriginal => "Open the original again",
            Self::ShowInFolder if cfg!(target_os = "macos") => "Show in Finder",
            Self::ShowInFolder if cfg!(target_os = "windows") => "Show in File Explorer",
            Self::ShowInFolder => "Show in Files",
            Self::CopyPath => "Copy path",
            Self::CopyFolderPath => "Copy folder path",
        }
    }

    pub const fn copies_path(self) -> bool {
        matches!(self, Self::CopyPath | Self::CopyFolderPath)
    }

    pub const fn copy_choice(self) -> crate::wire::download::CopyChoice {
        use crate::wire::download::CopyChoice;
        match self {
            Self::OpenOriginal => CopyChoice::Original,
            _ => CopyChoice::Working,
        }
    }

    /// The file command's keyboard shortcut, written for this computer.
    pub const fn shortcut(self) -> Option<&'static str> {
        match self.keys() {
            [key] => Some(*key),
            _ => None,
        }
    }

    pub(super) const fn keys(self) -> &'static [&'static str] {
        match (self, cfg!(target_os = "macos")) {
            (Self::OpenIn, true) => &["⇧⌘O"],
            (Self::OpenIn, false) => &["Ctrl+Shift+O"],
            (Self::OpenInDefaultApp, true) => &["⌘O"],
            (Self::OpenInDefaultApp, false) => &["Ctrl+O"],
            (Self::CopyPath, true) => &["⌥⌘C"],
            (Self::CopyPath, false) => &["Ctrl+Alt+C"],
            (Self::OpenOriginal | Self::ShowInFolder | Self::CopyFolderPath, _) => &[],
        }
    }
}

/// Finds a file command by key once the app has established Cmd or Ctrl is down.
pub fn file_key(key: &str, alt: bool, shift: bool) -> Option<FileCommand> {
    match key {
        "o" if !alt && shift => Some(FileCommand::OpenIn),
        "o" if !alt => Some(FileCommand::OpenInDefaultApp),
        "c" if alt && !shift => Some(FileCommand::CopyPath),
        _ => None,
    }
}

/// The document header offers the same file controls even before its read returns.
pub const HEADER_COMMANDS: [FileCommand; 2] = [FileCommand::OpenIn, FileCommand::CopyPath];
/// The picture's keyboard controls, shown only under an image.
pub const IMAGE_KEYS: &str = "Zoom: + / − · 0 Fit · 1 Full size";

/// Which body is taking the reader's shortcuts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReaderBody {
    /// Reading, text without notes, source, a page, video or an unavailable preview.
    Plain,
    /// Markdown with a notes margin.
    Notes {
        /// A note field has the keyboard.
        writing: bool,
        /// A passage is selected for a note.
        selected: bool,
        /// A round is ready for a Send press.
        can_send: bool,
    },
    /// A decoded picture with a measured viewport.
    Picture {
        /// The picture extends past the viewport and can be panned.
        pan: bool,
    },
    /// A code change with a list of files and their differences.
    Changes {
        /// The number of files available to step between.
        files: usize,
    },
    /// Two versions of an attachment.
    Comparison {
        /// The comparison has finished loading and can switch views.
        loaded: bool,
        /// The formatted view can limit itself to the changed lines.
        formatted: bool,
        /// There are changes to step between.
        marked: bool,
    },
}

/// The reader's footer shows whole shortcuts, least important first, so they
/// can give way on a narrow surface without hiding the body-specific keys first.
/// Escape is added by the dialog frame.
pub fn reader_hints(body: ReaderBody, versions: Option<bool>, file_actions: bool) -> Vec<Hint> {
    reader_hints_with_find(body, versions, file_actions, find::Hints::Unavailable)
}

/// The key chips that invoke a reader action and the action label.
pub type Hint = (&'static [&'static str], &'static str);

/// Reader shortcuts, accounting for the body and whether the find field has focus.
/// `versions` is there for a file with earlier versions, and says whether the
/// reader can show what changed since one of them.
pub fn reader_hints_with_find(
    body: ReaderBody,
    versions: Option<bool>,
    file_actions: bool,
    find: find::Hints,
) -> Vec<Hint> {
    if let Some(hints) = find.field() {
        return hints;
    }
    let mut hints: Vec<Hint> = vec![(super::work_side::WIDTH_HINT.0, "Resize reader")];
    hints.extend(find.find());
    for (action, label) in [
        (FileCommand::OpenInDefaultApp, "Launch default application"),
        (FileCommand::CopyPath, "Copy path"),
        (FileCommand::OpenIn, "Choose app"),
    ] {
        if file_actions || action == FileCommand::OpenIn {
            hints.push((action.keys(), label));
        }
    }
    if let Some(compares) = versions
        && !matches!(
            body,
            ReaderBody::Notes { writing: true, .. } | ReaderBody::Notes { selected: true, .. }
        )
    {
        hints.push((&["v"], "Older version"));
        if compares {
            hints.push((&["c"], "Toggle comparison"));
        }
    }
    match body {
        ReaderBody::Plain => {}
        ReaderBody::Notes {
            writing,
            selected,
            can_send,
        } => {
            if !writing {
                hints.push((&[COMMENT_KEY], "Comment on whole document"));
                if selected {
                    hints.extend([
                        (&["c"][..], "Annotate passage"),
                        (&["q"][..], "Ask question"),
                        (&["s"][..], "Suggest revision"),
                    ]);
                }
            }
            if can_send {
                hints.push((&[SEND_KEY], "Send notes"));
            }
        }
        ReaderBody::Picture { pan } => {
            if pan {
                hints.push((&["↑", "↓", "←", "→"], "Pan image"));
            }
            hints.extend([
                (&["+", "−"][..], "Zoom"),
                (&["1"][..], "Actual size"),
                (&["0"][..], "Fit"),
            ]);
        }
        ReaderBody::Changes { files } => {
            if files > 1 {
                hints.extend([
                    (&["Home", "End"][..], "First/last file"),
                    (&["n", "p"][..], "Step between files"),
                ]);
            }
            if files > 0 {
                hints.push((&["↑", "↓", "PgUp", "PgDn"], "Scroll diff"));
            }
        }
        ReaderBody::Comparison {
            loaded: true,
            formatted,
            marked,
        } if versions.is_some() => {
            hints.push((&["s"], "Switch source/formatted"));
            if formatted {
                hints.push((&["u"], "Changed lines only"));
            }
            if marked {
                hints.push((&["n", "p"], "Next/previous difference"));
            }
        }
        ReaderBody::Comparison { .. } => {}
    }
    hints
}

/// The footer's shortcuts for a file on another computer. Its path can be
/// copied, unless `can_copy` is off, and nothing opens it here.
pub fn elsewhere_hints(can_copy: bool) -> Vec<Hint> {
    let copy = (FileCommand::CopyPath.keys(), "Copy path");
    [(super::work_side::WIDTH_HINT.0, "Resize reader")]
        .into_iter()
        .chain(can_copy.then_some(copy))
        .collect()
}

#[cfg(test)]
mod reader_hint_tests {
    use super::*;

    fn body_keys(body: ReaderBody, versions: bool) -> Vec<&'static str> {
        reader_hints(body, versions.then_some(true), false)
            .into_iter()
            .skip(2) // Width and the in-window file menu also work during a read.
            .flat_map(|(keys, _)| keys.iter().copied())
            .collect()
    }

    #[test]
    fn a_plain_body_only_offers_dialog_and_available_file_commands() {
        assert!(body_keys(ReaderBody::Plain, false).is_empty());
        assert_eq!(
            reader_hints(ReaderBody::Plain, None, true)
                .into_iter()
                .skip(1)
                .flat_map(|(keys, _)| keys.iter().copied())
                .collect::<Vec<_>>(),
            [
                FileCommand::OpenInDefaultApp,
                FileCommand::CopyPath,
                FileCommand::OpenIn
            ]
            .map(|command| command.shortcut().unwrap()),
        );
    }

    #[test]
    fn the_picture_foot_offers_zoom_and_only_offers_pan_when_the_image_extends_past_its_view() {
        assert_eq!(
            body_keys(ReaderBody::Picture { pan: false }, false),
            ["+", "−", "1", "0"]
        );
        assert_eq!(
            body_keys(ReaderBody::Picture { pan: true }, false),
            ["↑", "↓", "←", "→", "+", "−", "1", "0"]
        );
    }

    #[test]
    fn notes_offer_passage_keys_for_selected_text_and_send_for_a_ready_round() {
        assert_eq!(
            body_keys(
                ReaderBody::Notes {
                    writing: false,
                    selected: false,
                    can_send: false
                },
                true
            ),
            ["v", "c", COMMENT_KEY]
        );
        assert_eq!(
            body_keys(
                ReaderBody::Notes {
                    writing: false,
                    selected: true,
                    can_send: false
                },
                true
            ),
            [COMMENT_KEY, "c", "q", "s"]
        );
        assert_eq!(
            body_keys(
                ReaderBody::Notes {
                    writing: true,
                    selected: false,
                    can_send: true
                },
                true
            ),
            [SEND_KEY]
        );
        assert!(
            body_keys(
                ReaderBody::Notes {
                    writing: true,
                    selected: false,
                    can_send: false
                },
                true
            )
            .is_empty()
        );
    }

    #[test]
    fn a_revision_offers_version_keys_before_comparison_shortcuts_can_act() {
        for body in [
            ReaderBody::Plain,
            ReaderBody::Comparison {
                loaded: false,
                formatted: false,
                marked: false,
            },
        ] {
            assert_eq!(body_keys(body, true), ["v", "c"]);
        }
        assert_eq!(
            body_keys(
                ReaderBody::Comparison {
                    loaded: true,
                    formatted: false,
                    marked: false
                },
                true
            ),
            ["v", "c", "s"]
        );
        assert_eq!(
            body_keys(
                ReaderBody::Comparison {
                    loaded: true,
                    formatted: true,
                    marked: false
                },
                true
            ),
            ["v", "c", "s", "u"]
        );
        assert_eq!(
            body_keys(
                ReaderBody::Comparison {
                    loaded: true,
                    formatted: true,
                    marked: true
                },
                true
            ),
            ["v", "c", "s", "u", "n", "p"]
        );
    }

    #[test]
    fn the_code_changes_foot_distinguishes_scrolling_from_stepping_between_files() {
        assert!(body_keys(ReaderBody::Changes { files: 0 }, false).is_empty());
        assert_eq!(
            body_keys(ReaderBody::Changes { files: 1 }, false),
            ["↑", "↓", "PgUp", "PgDn"]
        );
        assert_eq!(
            body_keys(ReaderBody::Changes { files: 3 }, false),
            ["Home", "End", "n", "p", "↑", "↓", "PgUp", "PgDn"]
        );
    }
}

/// The placeholder for a menu that is still finding the file's apps.
pub const FINDING_APPS: &str = "Finding apps…";
/// What the file menu says when no app can open the file's kind.
pub const NO_APP: &str = "No app on this computer opens this kind of file";
/// What the file menu says when the apps could not be read.
pub const APP_LOOKUP_FAILED: &str = "The apps for this file could not be found.";
/// The detail of an app the computer normally uses to open this kind of file.
pub const DEFAULT_APP: &str = "Default";
/// Why a file action failed, keeping specific integrity and safety refusals.
pub fn file_action_failure(words: &str, reason: String, program_refusal: &str) -> String {
    match reason.as_str() {
        reason if reason == program_refusal => reason.into(),
        crate::wire::download::TOO_LARGE | crate::wire::download::NOT_INTACT => reason,
        "This file is still being written. Try again when it is finished." => reason,
        _ => words.into(),
    }
}

/// The fallback error when Copy path cannot complete.
pub const COPY_FAILED: &str = "The file’s path could not be copied.";
/// The fallback error when a file could not be opened or shown in its folder.
pub const OPEN_FAILED: &str = "The file could not be opened.";
/// The Page face's directions when a reader has only the source.
pub const PAGE_SOURCE_FALLBACK: &str = "The page’s source is under Source.";
/// The page face's tab.
pub const PAGE: &str = "Page";
/// The source face's tab.
pub const SOURCE: &str = "Source";
/// The tab that shows rendered Markdown instead of numbered lines.
pub const FORMATTED: &str = "Formatted";
/// The close button's spoken label.
pub const CLOSE: &str = "Close";

/// The name on the way back to the ask's details.
pub const DETAILS: &str = "Details";
/// The spoken label of the way back to the ask's details.
pub const BACK_TO_DETAILS: &str = "Back to the details";
/// The label of the arrow that steps to the previous attached file.
pub const PREVIOUS_FILE: &str = "Previous file";
/// The label of the arrow that steps to the next attached file.
pub const NEXT_FILE: &str = "Next file";
/// The space an arrow holds even when there is no file in its direction.
pub const FILE_ARROW_WIDTH: f32 = 36.;

/// The attached files, by their places in the ask's whole attachment list.
pub fn files(ask: &Ask) -> Vec<usize> {
    ask.attachments
        .iter()
        .enumerate()
        .filter(|(_, a)| matches!(a.what, Attached::File { .. }))
        .map(|(at, _)| at)
        .collect()
}

/// The shown document's place in the ask's attachment list.
pub fn reading_at(ask: &Ask, document: &Document) -> Option<usize> {
    ask.attachments
        .iter()
        .position(|a| matches!(document, Document::Attachment { index, .. } if *index == a.index))
}

/// The file attached at a place in the list, if that row holds a file.
pub fn attachment_at(ask: &Ask, at: usize) -> Option<Document> {
    let attachment = ask.attachments.get(at)?;
    let Attached::File {
        artifact,
        mime,
        source_path,
        ..
    } = &attachment.what
    else {
        return None;
    };
    Some(Document::Attachment {
        ask: ask.id.clone(),
        index: attachment.index,
        artifact: artifact.clone(),
        title: attachment.title.clone(),
        mime: mime.clone(),
        source_path: source_path.clone(),
    })
}

/// The file a pending ask currently carries at the shown attachment's index.
pub fn current_attachment(document: &Document, asks: &[Ask]) -> Option<Document> {
    let Document::Attachment { ask, .. } = document else {
        return None;
    };
    let ask = asks.iter().find(|held| held.id == *ask)?;
    attachment_at(ask, reading_at(ask, document)?)
}

/// How to read the attached file through its ask, by id for an earlier version.
/// `apart`: another Fonso has or had the ask. The module that keeps the file then
/// refuses the person a read that names the ask, and takes one by the file's own id.
pub fn attachment_address(document: &Document, asks: &[Ask], apart: bool) -> Option<Address> {
    let Document::Attachment {
        ask,
        index,
        artifact,
        ..
    } = document
    else {
        return None;
    };
    if apart {
        return Some(Address::Artifact(artifact.clone()));
    }
    if let Some(held) = asks.iter().find(|held| held.id == *ask)
        && !held.attachments.iter().any(|attachment| attachment.index == *index && matches!(&attachment.what, Attached::File { artifact: current, .. } if current == artifact))
    {
        return Some(Address::AskArtifact { ask: ask.clone(), artifact: artifact.clone() });
    }
    Some(Address::Attachment {
        ask: ask.clone(),
        index: *index,
        artifact: artifact.clone(),
    })
}

/// The controls stepping through the ask's files when more than one can show.
pub struct AttachmentSteps {
    at: usize,
    of: usize,
    /// The previous file's place in the attachment list, absent at the start.
    pub previous: Option<usize>,
    /// The next file's place in the attachment list, absent at the end.
    pub next: Option<usize>,
}

impl AttachmentSteps {
    /// The current file's visible place among the ask's files.
    pub fn label(&self) -> String {
        format!("{} of {}", self.at + 1, self.of)
    }
}

/// The count and steps around a file shown beside the ask's answer controls.
pub fn attachment_steps(ask: &Ask, reading: Option<usize>) -> Option<AttachmentSteps> {
    let files = files(ask);
    let at = files.iter().position(|f| Some(*f) == reading)?;
    (files.len() > 1).then(|| AttachmentSteps {
        at,
        of: files.len(),
        previous: at.checked_sub(1).map(|i| files[i]),
        next: files.get(at + 1).copied(),
    })
}

/// What an attachment key does while the ask itself, not a field, holds focus.
#[derive(Debug, PartialEq, Eq)]
pub enum AttachmentKey {
    /// Shows the details in place of the file.
    Details,
    /// The step was handled, with no next file at an end where it doesn't wrap.
    Step(Option<usize>),
}

/// Resolves the ask's attachment keys. While a file is open, Left and Right
/// step through the files, in a form too; Esc goes back to the details,
/// where a form's arrows move between its choices again.
pub fn attachment_key(ask: &Ask, reading: Option<usize>, key: &str) -> Option<AttachmentKey> {
    match key {
        "escape" if reading.is_some() => Some(AttachmentKey::Details),
        "o" => {
            let files = files(ask);
            if files.is_empty() {
                return None;
            }
            let at = files.iter().position(|f| Some(*f) == reading);
            let next = at.map_or(files[0], |at| files[(at + 1) % files.len()]);
            Some(AttachmentKey::Step(Some(next)))
        }
        "left" | "right" if reading.is_some() => {
            let steps = attachment_steps(ask, reading);
            Some(AttachmentKey::Step(steps.and_then(|steps| {
                if key == "left" {
                    steps.previous
                } else {
                    steps.next
                }
            })))
        }
        _ => None,
    }
}

/// What a press on an attachment row leaves shown: its file or the details.
pub fn toggle_attachment(reading: Option<usize>, pressed: usize) -> Option<usize> {
    (reading != Some(pressed)).then_some(pressed)
}

/// Whether two versions of `document` can be shown as changes. Changes are
/// drawn as text, so a file whose type says it is a picture, a video or a PDF
/// has none to draw: its versions are looked at one at a time. The type is
/// judged from the file's name and declared type, before anything is read,
/// so the reader neither opens on a comparison it can't draw nor offers one.
/// A file that claims to be text and isn't is found out only when both
/// versions are read; the comparison then says why it is empty.
pub fn compares_as_text(document: &Document) -> bool {
    let Document::Attachment {
        title,
        mime,
        source_path,
        ..
    } = document
    else {
        return true;
    };
    let name = source_path.as_deref().unwrap_or(title);
    matches!(
        shape(name, mime.as_deref(), &[]),
        Shape::Markdown | Shape::Source
    )
}

/// A page's source with the data of its embedded files left out. A picture of
/// 80 KB is one word of 110,000 letters that nobody can read. Its size stands
/// there in place of it, with the last letters of a digest, so a picture that was
/// replaced by one of the same size still shows as a change.
pub fn without_embedded_data(source: &str) -> std::borrow::Cow<'_, str> {
    const MARK: &str = ";base64,";
    /// Shorter data, such as a small icon's, stays as it is.
    const LONG: usize = 200;
    let mut short = String::new();
    let mut kept = 0;
    let mut from = 0;
    while let Some(at) = source[from..].find(MARK) {
        let start = from + at + MARK.len();
        let data = &source.as_bytes()[start..];
        let len = data
            .iter()
            .position(|b| !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=')))
            .unwrap_or(data.len());
        from = start + len;
        if len < LONG {
            continue;
        }
        short.push_str(&source[kept..start]);
        let digest = Sha256::digest(&data[..len]);
        short.push_str(&format!(
            "\u{2026}({}, {:02x}{:02x}{:02x})",
            sizes::size(len as u64 / 4 * 3),
            digest[0],
            digest[1],
            digest[2]
        ));
        kept = from;
    }
    if kept == 0 {
        return source.into();
    }
    short.push_str(&source[kept..]);
    short.into()
}

/// The text read for `address`: `None` while it is still being read, and
/// `Some(None)` when it can't be compared as text.
pub fn held_text(content: Option<&Content>) -> Option<Option<&str>> {
    match content {
        Some(Content::Bytes { bytes, .. }) => Some(
            std::str::from_utf8(bytes)
                .ok()
                .filter(|text| !text.contains('\0')),
        ),
        Some(Content::Failed { .. } | Content::TooLarge { .. }) => Some(None),
        None | Some(Content::Reading) => None,
    }
}

/// One stored version of a file attached to an ask.
pub struct AttachmentVersion {
    /// The file's stored artifact id.
    pub artifact: String,
    /// When the ask received this version, when known.
    pub attached_at_ms: Option<i64>,
}

impl AttachmentVersion {
    /// The version's label, with the date only when it was recorded.
    pub fn label(&self, index: usize, current: bool, zone: crate::clock::Zone) -> String {
        let label = if current {
            "Current".to_string()
        } else {
            format!("Version {}", index + 1)
        };
        let date = self
            .attached_at_ms
            .and_then(|ms| zone.at(ms))
            .map(|date| date.format("%e %b %H:%M").to_string());
        match date {
            Some(date) => format!("{label} · {}", date.trim()),
            None => label,
        }
    }
}

/// The versions of an ask's attached file, oldest to newest.
pub struct AttachmentHistory {
    /// The attachment the ask carries now.
    pub current: Document,
    versions: Vec<AttachmentVersion>,
}

impl AttachmentHistory {
    /// The versions of the file, including the current one at the end.
    pub fn versions(&self) -> &[AttachmentVersion] {
        &self.versions
    }

    /// The artifact id of the current version.
    pub fn latest(&self) -> &str {
        &self
            .versions
            .last()
            .expect("history includes the current version")
            .artifact
    }

    /// Shows version `at`, keeping the question it came from.
    pub fn version(&self, at: usize) -> Option<Document> {
        let mut document = self.current.clone();
        if let Document::Attachment { artifact, .. } = &mut document {
            *artifact = self.versions.get(at)?.artifact.clone();
        }
        Some(document)
    }

    /// The next older version, wrapping from the oldest back to the current one.
    pub fn older(&self, shown: &str) -> Document {
        let latest = self.versions.len() - 1;
        let at = self
            .versions
            .iter()
            .position(|version| version.artifact == shown)
            .unwrap_or(latest);
        self.version(at.checked_sub(1).unwrap_or(latest))
            .expect("history includes the current version")
    }

    /// The version to compare against, preferring the version read before this one.
    pub fn baseline(&self, shown: &Document, last_opened: Option<&str>) -> String {
        let Document::Attachment {
            artifact: shown, ..
        } = shown
        else {
            return self.latest().to_string();
        };
        if shown != self.latest() {
            return shown.clone();
        }
        last_opened
            .unwrap_or(&self.versions[self.versions.len() - 2].artifact)
            .to_string()
    }

    /// The baseline to show on opening a revision, when the person saw an earlier version.
    pub fn initially_compare(&self, shown: &Document, last_opened: Option<&str>) -> Option<String> {
        let Document::Attachment { artifact, .. } = shown else {
            return None;
        };
        if artifact != self.latest() {
            return None;
        }
        let last = last_opened?;
        (last != artifact && self.versions.iter().any(|v| v.artifact == last))
            .then(|| last.to_string())
    }

    /// The heading over a pair of versions being compared.
    pub fn changes_heading(
        &self,
        baseline: &str,
        last_opened: Option<&str>,
        zone: crate::clock::Zone,
    ) -> Option<String> {
        if last_opened == Some(baseline) {
            Some("Changes since the version you last saw".to_string())
        } else {
            let index = self.versions.iter().position(|v| v.artifact == baseline)?;
            Some(format!(
                "Changes since {}",
                self.versions[index].label(index, false, zone)
            ))
        }
    }
}

/// Whether an attachment's key changes its version or the way it is shown.
pub enum VersionKey {
    /// Steps to the next older version.
    Older,
    /// Switches between the file and its changes.
    Compare,
    /// Goes to the next marked change in the Markdown.
    NextChange,
    /// Goes to the previous marked change in the Markdown.
    PreviousChange,
    /// Turns the rich Markdown comparison into a comparison of source lines.
    SourceChanges,
    /// Shows only the lines with changes.
    OnlyChanges,
}

/// The unmodified key pressed while a revised attachment, not a note field, has focus.
pub fn version_key(key: &str, comparing: bool) -> Option<VersionKey> {
    Some(match key {
        "c" => VersionKey::Compare,
        "v" => VersionKey::Older,
        "n" if comparing => VersionKey::NextChange,
        "p" if comparing => VersionKey::PreviousChange,
        "s" if comparing => VersionKey::SourceChanges,
        "u" if comparing => VersionKey::OnlyChanges,
        _ => return None,
    })
}

/// A note being written takes its own keys. On the file itself, a passage
/// selected for a note also takes precedence over the version keys.
pub fn version_keys_held(writing: bool, selected: bool, comparing: bool) -> bool {
    writing || (selected && !comparing)
}

/// The button that shows a stored version without comparing it.
pub fn version_mode(current: bool) -> &'static str {
    if current { "As it is" } else { "As it was" }
}
/// The button that compares the shown attachment with another version.
pub const CHANGES_SINCE: &str = "Changes since";
/// What shows while either version is still being read.
pub const READING_VERSIONS: &str = "Reading both versions…";
/// Why two versions cannot be compared.
pub const NOT_COMPARABLE: &str = "These versions can’t be compared as text.";
/// What shows above an earlier attachment when the ask now carries a newer one.
pub const NEWER_VERSION: &str = "A newer version of this file exists.";
/// The button that opens the attachment the ask now carries.
pub const OPEN_NEWER_VERSION: &str = "Open the newer version";

/// The title tile for the shape the document shows.
pub fn tile(shape: Option<&Shape>, page: bool, link: bool, changes: bool) -> artifacts::Kind {
    use artifacts::Kind;
    if page {
        return Kind::Page;
    }
    if link {
        return Kind::Link;
    }
    if changes {
        return Kind::Code;
    }
    match shape {
        Some(Shape::Image(_)) => Kind::Image,
        Some(Shape::Video(_)) => Kind::Video,
        Some(Shape::Pdf) => Kind::Pdf,
        Some(Shape::Source) => Kind::Code,
        _ => Kind::Markdown,
    }
}

/// The file's versions when the ask holds more than one and it knows the one shown.
pub fn attachment_history(document: &Document, asks: &[Ask]) -> Option<AttachmentHistory> {
    let Document::Attachment {
        ask,
        index,
        artifact: shown,
        ..
    } = document
    else {
        return None;
    };
    let ask = asks.iter().find(|held| held.id == *ask)?;
    let at = ask
        .attachments
        .iter()
        .position(|attachment| attachment.index == *index)?;
    let Attached::File {
        artifact,
        earlier,
        attached_at_ms,
        ..
    } = &ask.attachments[at].what
    else {
        return None;
    };
    if earlier.is_empty() || (shown != artifact && !earlier.iter().any(|v| &v.artifact == shown)) {
        return None;
    }
    let mut versions: Vec<_> = earlier
        .iter()
        .map(|version| AttachmentVersion {
            artifact: version.artifact.clone(),
            attached_at_ms: version.attached_at_ms,
        })
        .collect();
    versions.push(AttachmentVersion {
        artifact: artifact.clone(),
        attached_at_ms: *attached_at_ms,
    });
    Some(AttachmentHistory {
        current: attachment_at(ask, at)?,
        versions,
    })
}

/// Non-image reads use the same retry choices without calling the file an image.
pub fn chat_file_failure(
    failed: &crate::wire::media::Failed,
    name: &str,
    mime: Option<&str>,
) -> (String, bool) {
    use crate::wire::media::{Failed, Refused};
    if artifacts::kind_for("file", mime.unwrap_or_default(), name) == artifacts::Kind::Image {
        return image_failure(failed);
    }
    match failed {
        Failed::Refused(Refused::TooLarge) => {
            ("This file is too large to show here.".into(), false)
        }
        Failed::Refused(Refused::NotImage) => ("This file can\u{2019}t be shown.".into(), false),
        Failed::Refused(Refused::UnknownMedia) => {
            ("This chat no longer holds this file.".into(), false)
        }
        _ => image_failure(failed),
    }
}

/// Why a chat's image can't be shown, in words for the person, and whether
/// reading it again may help.
pub fn image_failure(failed: &crate::wire::media::Failed) -> (String, bool) {
    use crate::wire::media::{Failed, Refused};
    match failed {
        Failed::Refused(Refused::TooLarge) => {
            ("This image is too large to show here.".into(), false)
        }
        Failed::Refused(Refused::NotImage) => (
            "This file isn\u{2019}t an image that can be shown.".into(),
            false,
        ),
        Failed::Refused(Refused::UnknownMedia) => {
            ("This chat no longer holds this image.".into(), false)
        }
        Failed::Refused(Refused::Unsupported) => (
            "This chat keeps no copy of the files sent to it.".into(),
            false,
        ),
        Failed::Retry(reason) => (reason.clone(), true),
    }
}

/// Where Prefrontal finds the page for `document`, when it is an HTML page this
/// app shows as one: a file attached to a question, or an HTML file an
/// agent's chat links to without naming a line. For such a link the source
/// names the path together with the harness and session of the chat that
/// linked to it, which is how Prefrontal's page read identifies a file. An
/// HTML link naming a line opens the numbered source instead of the page.
pub fn page_source(document: &Document) -> Option<crate::wire::page::Source> {
    match document {
        // Prefrontal names an attachment stored as an artifact by that
        // artifact's id; the app holds only such attachments.
        Document::Attachment {
            ask,
            artifact,
            title,
            mime,
            ..
        } if is_html(title, mime.as_deref()) => Some(crate::wire::page::Source::Ask {
            ask: ask.clone(),
            artifact: artifact.clone(),
        }),
        Document::File {
            path,
            line: None,
            from: Some((harness, session)),
            ..
        } if is_html(path, None) => Some(crate::wire::page::Source::Path {
            harness: harness.clone(),
            session: session.clone(),
            path: path.clone(),
        }),
        _ => None,
    }
}

/// [`page_source`], and for a stored artifact, the artifact itself once
/// its name `name` or type `mime` says it is an HTML page: Prefrontal finds
/// the page by the artifact's id, as it does for the Artifacts place's
/// reader.
pub fn page_source_named(
    document: &Document,
    name: &str,
    mime: Option<&str>,
) -> Option<crate::wire::page::Source> {
    page_source(document).or_else(|| match document {
        Document::Artifact { id } if is_html(name, mime) => {
            Some(crate::wire::page::Source::Artifact {
                artifact: id.clone(),
            })
        }
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_file_and_its_ask_attachment_share_the_artifact_list_words() {
        for (mime, title, size, expected) in [
            ("text/markdown", "Trail.md", Some(370), "Markdown · 370 B"),
            ("application/pdf", "Trail.pdf", Some(44), "PDF · 44 B"),
            ("image/png", "Trail.png", Some(2048), "Image · 2 KB"),
            ("", "Trail.pdf", None, "PDF"),
        ] {
            let file = Document::Attachment {
                ask: "ask_trail".into(),
                index: 0,
                artifact: "trail".into(),
                title: title.into(),
                mime: (!mime.is_empty()).then(|| mime.into()),
                source_path: None,
            };
            assert_eq!(stored_detail("file", title, mime, size), expected);
            assert_eq!(
                crate::panes::ask_dialog::file_detail(Some(mime), size, title),
                expected
            );
            assert_eq!(initial_head(&file).1, expected.split(" · ").next().unwrap());
        }
    }

    /// A file of a question that another Fonso has is asked for by its own id: a read
    /// that names the question is refused.
    #[test]
    fn a_file_of_another_fonsos_question_is_read_by_its_own_id() {
        let file = Document::Attachment {
            ask: "ask_hire".into(),
            index: 1,
            artifact: "art_plan".into(),
            title: "plan.md".into(),
            mime: None,
            source_path: None,
        };
        assert_eq!(
            attachment_address(&file, &[], true),
            Some(Address::Artifact("art_plan".into()))
        );
        assert!(matches!(
            attachment_address(&file, &[], false),
            Some(Address::Attachment { index: 1, .. })
        ));
    }

    #[test]
    fn a_file_on_another_computer_keeps_its_name_and_path_and_is_never_read_here() {
        let on = |path: &str, computer: Option<&str>| Document::Elsewhere {
            path: path.into(),
            computer: computer.map(str::to_owned),
        };
        let page = on("/site/index.html", Some("studio"));
        assert_eq!(
            initial_head(&page),
            ("index.html".into(), "/site/index.html".into())
        );
        assert_eq!(original_path(&page), Some("/site/index.html"));
        assert_eq!(page_source_named(&page, "index.html", None), None);
        assert_eq!(attachment_address(&page, &[], false), None);
        assert_eq!(notes::subject(&page, b"", |_, _| Some("a".into())), None);
        assert_eq!(name(&on("/site/", None)), "site");
        assert_eq!(name(&on(r"C:\site\notes.md", None)), "notes.md");
        let says = |path, computer| elsewhere(path, computer);
        assert_eq!(says("/a.md", Some("studio")), "This file is on studio.");
        assert_eq!(says("/a.md", None), "This file is on another computer.");
        assert_eq!(says("/site/", Some("studio")), "This folder is on studio.");
        let keys: Vec<_> = elsewhere_hints(true).into_iter().map(|h| h.1).collect();
        assert_eq!(keys, ["Resize reader", "Copy path"]);
        assert_eq!(elsewhere_hints(false).len(), 1);
    }

    #[test]
    fn an_html_artifact_is_a_page_once_its_name_or_type_says_so() {
        let artifact = Document::Artifact {
            id: "art_page".into(),
        };
        let page = Some(crate::wire::page::Source::Artifact {
            artifact: "art_page".into(),
        });
        assert_eq!(page_source_named(&artifact, "art_page", None), None);
        assert_eq!(page_source_named(&artifact, "index.html", None), page);
        assert_eq!(
            page_source_named(&artifact, "art_page", Some("text/html; charset=utf-8")),
            page
        );
        assert_eq!(
            page_source_named(&artifact, "plan.md", Some("text/markdown")),
            None
        );
        let file = Document::File {
            path: "/site/index.html".into(),
            line: None,
            last_line: None,
            from: None,
        };
        assert_eq!(
            page_source_named(&file, "index.html", Some("text/html")),
            None,
            "a file with no chat to name it stays source"
        );
    }

    /// A file this app holds is called by what it is, and a picture without a
    /// telling name still an image.
    #[test]
    fn a_held_file_is_called_by_its_own_kind() {
        let detail = |name: &str, known| {
            initial_head(&Document::Held {
                known,
                name: name.into(),
                mime: String::new(),
                bytes: vec![0; 5].into(),
            })
            .1
        };
        assert_eq!(detail("notes.md", None), "Markdown \u{b7} 5 B");
        assert_eq!(detail("Shot 12:40.png", None), "Image \u{b7} 5 B");
        assert_eq!(detail("Pasted picture", None), "Image \u{b7} 5 B");
        let pdf = Some(artifacts::Kind::Pdf);
        assert_eq!(detail("Report", pdf), "PDF \u{b7} 5 B");
    }

    #[test]
    fn a_pdf_by_name_or_declared_type_shows_as_a_pdf_and_nothing_else_moves() {
        for (name, mime) in [
            ("Report.pdf", None),
            ("REPORT.PDF", Some("application/octet-stream")),
            ("Report", Some("application/pdf")),
            ("Report", Some("Application/PDF; charset=binary")),
            ("Report.txt", Some(" application/pdf ;name=x")),
        ] {
            assert_eq!(
                shape(name, mime, b"%PDF-1.7"),
                Shape::Pdf,
                "{name} {mime:?}"
            );
        }
        // A picture's type still wins, as it did before PDFs were shown.
        assert_eq!(
            shape("scan.pdf", Some("image/png"), b"x"),
            Shape::Image(ImageFormat::Png)
        );
        // Other files a name or type doesn't place stay where they were.
        assert_eq!(
            shape("report", Some("application/octet-stream"), b"%PDF\0"),
            Shape::Unknown("This file, 5 B, isn\u{2019}t text this app can show.".into())
        );
        assert_eq!(shape("pdf", None, b"plain"), Shape::Source);
        assert_eq!(
            shape("clip.mp4", Some("video/mp4"), b"x"),
            Shape::Video("video/mp4".into())
        );
        assert_eq!(
            tile(Some(&Shape::Pdf), false, false, false),
            artifacts::Kind::Pdf
        );
    }
    #[test]
    fn reader_version_labels_only_date_versions_with_recorded_dates() {
        let mut version = AttachmentVersion {
            artifact: "file".into(),
            attached_at_ms: None,
        };
        assert_eq!(
            version.label(0, false, crate::clock::Zone::Local),
            "Version 1"
        );
        assert_eq!(version.label(2, true, crate::clock::Zone::Local), "Current");
        version.attached_at_ms = Some(1700000000000);
        assert!(
            version
                .label(0, false, crate::clock::Zone::Local)
                .starts_with("Version 1 · ")
        );
        assert!(
            version
                .label(2, true, crate::clock::Zone::Local)
                .starts_with("Current · ")
        );
    }

    #[test]
    fn only_files_that_show_as_text_have_changes_to_compare() {
        let file = |title: &str, mime: Option<&str>, path: Option<&str>| Document::Attachment {
            ask: "ask".into(),
            index: 0,
            artifact: "stored".into(),
            title: title.into(),
            mime: mime.map(Into::into),
            source_path: path.map(Into::into),
        };
        for (title, mime, path) in [
            ("Plan.md", Some("text/markdown"), None),
            ("Plan", Some("text/markdown; charset=utf-8"), None),
            ("main.rs", None, None),
            ("The plan", None, Some("/work/plan.md")),
            ("Notes", None, None),
        ] {
            assert!(compares_as_text(&file(title, mime, path)), "{title}");
        }
        for (title, mime, path) in [
            ("Where it is offered", Some("image/jpeg"), None),
            ("Where it is offered", None, Some("/work/1-where.jpg")),
            ("Map.png", None, None),
            ("A drawing", Some("image/svg+xml"), None),
            ("Report.pdf", None, None),
            ("Report", Some("application/pdf"), None),
            ("Walkthrough.mp4", Some("video/mp4"), None),
        ] {
            assert!(!compares_as_text(&file(title, mime, path)), "{title}");
        }
        // Only an ask's attachment has versions; anything else is left alone.
        assert!(compares_as_text(&Document::Artifact { id: "art".into() }));
    }

    #[test]
    fn a_pages_embedded_pictures_are_named_by_size_and_a_digest() {
        let page = |picture: &str| {
            format!("<img src=\"data:image/png;base64,{picture}\" alt=\"Today\"><p>Ünder it</p>")
        };
        let short = page("iVBORw0KGgo=");
        assert_eq!(without_embedded_data(&short), short);
        let (one, other) = ("A".repeat(4096), "B".repeat(4096));
        let old = page(&one);
        let old = without_embedded_data(&old);
        assert!(old.starts_with("<img src=\"data:image/png;base64,\u{2026}(3 KB, "));
        assert!(old.ends_with(")\" alt=\"Today\"><p>Ünder it</p>"));
        let new = page(&other);
        assert_ne!(old, without_embedded_data(&new));
        let both = format!("{}{}", page(&one), page(&other));
        assert_eq!(
            without_embedded_data(&both),
            format!("{old}{}", without_embedded_data(&new))
        );
    }

    #[test]
    fn notes_stay_beside_only_when_markdown_keeps_360_points() {
        assert!(notes_beside(680.));
        assert!(notes_beside(980.));
        assert!(!notes_beside(679.));
        assert!(!notes_beside(320.));
    }

    #[test]
    fn source_keeps_its_line_limit_and_says_when_the_link_is_past_it() {
        let text = "line\r\n".repeat(50_001);
        let (kept, note) = source_text(text.as_bytes(), Some(50_001));
        assert_eq!(kept.lines().count(), 50_000);
        assert_eq!(kept, format!("{}line", "line\r\n".repeat(49_999)));
        assert_eq!(
            note.as_deref(),
            Some("Showing the first 50000 of 50001 lines; line 50001 is past them.")
        );
        assert_eq!(source_row(Some(50_001)), None);
        assert_eq!(source_row(Some(120)), Some(119));
    }

    #[test]
    fn attachment_steps_count_only_files_and_only_o_wraps() {
        use crate::model::Attachment;
        let mut ask: Ask = serde_json::from_value(serde_json::json!({
            "id": "ask_12345678", "agent": "a", "kind": "ask", "at": 0,
            "q": "Which one?", "options": []
        }))
        .unwrap();
        let file = |index| Attachment {
            index,
            title: format!("file-{index}.md"),
            what: Attached::File {
                artifact: format!("art_{index}"),
                mime: None,
                bytes: None,
                source_path: None,
                attached_at_ms: None,
                earlier: Vec::new(),
            },
        };
        ask.attachments = vec![
            file(2),
            Attachment {
                index: 8,
                title: "Site".into(),
                what: Attached::Link {
                    url: "https://example.com".into(),
                    attached_at_ms: None,
                },
            },
            file(15),
        ];
        let first = attachment_steps(&ask, Some(0)).unwrap();
        assert_eq!(first.label(), "1 of 2");
        assert_eq!(first.previous, None);
        assert_eq!(first.next, Some(2));
        assert_eq!(
            attachment_key(&ask, Some(2), "right"),
            Some(AttachmentKey::Step(None))
        );
        assert_eq!(
            attachment_key(&ask, Some(2), "o"),
            Some(AttachmentKey::Step(Some(0)))
        );
        assert_eq!(
            attachment_key(&ask, Some(2), "escape"),
            Some(AttachmentKey::Details)
        );
        // A form's open file steps with the arrows too; without an open file
        // the form keeps them for its choices.
        ask.form = Some(crate::model::Form {
            revision: 1,
            questions: Vec::new(),
            earlier: Vec::new(),
        });
        assert_eq!(
            attachment_key(&ask, Some(2), "left"),
            Some(AttachmentKey::Step(Some(0)))
        );
        assert_eq!(attachment_key(&ask, None, "right"), None);
    }
}
