//! The same document view fits in its own reading dialog or beside an ask.

pub(crate) mod changes_view;
mod comparison;
mod draw;
pub(crate) use draw::{copy_path_button, open_in_button};
mod find;
mod folder;
mod front_matter;
pub(crate) mod listed;
pub(crate) mod native_page;
pub(crate) mod notes;
pub(crate) mod outside;
pub use outside::copy_text;
mod paired;
pub(crate) mod pdf_scenes;
mod picture;
mod read;
pub(crate) mod scenes;

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod changes_tests;
#[cfg(test)]
tests_in! { document: mod comparison_tests; }
#[cfg(test)]
tests_in! { document: mod copy_tests; }
#[cfg(test)]
tests_in! { document: mod diagram_tests; }
#[cfg(test)]
tests_in! { document: mod elsewhere_tests; }
#[cfg(test)]
tests_in! { document: mod find_tests; }
#[cfg(test)]
tests_in! { document: mod front_matter_tests; }
#[cfg(test)]
tests_in! { document: mod long_line_tests; }
#[cfg(test)]
tests_in! { document: mod markdown_link_tests; }
#[cfg(all(test, not(debug_assertions)))]
mod markdown_link_timing;
#[cfg(test)]
tests_in! { document: mod menu_tests; }
#[cfg(test)]
tests_in! { document: mod tests; }

use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, mpsc},
};

use alfonso_core::panes::reader_timing::ReadAsked;
use alfonso_core::wire::artifacts::{Content, Described};
use alfonso_core::{
    history::Document,
    links::{self, Target},
    model::{Ask, Attached},
    panes::{
        ask_dialog::{Edge, WidthChange, file_news::FileNews},
        document::{self as rules, ReaderLayout},
        words::LinkOrigin,
    },
    wire::quick_chat::listed_computer,
};
use rune::{Key, KeyEvent, Mods, Tx};

use crate::source::reader_reads::{ReadReply, VisibleFile, reader_time};
use crate::state::{Which, WindowId};
use crate::{
    dialog::{Dialog, SURFACE, resize},
    state::App,
};
use read::Reply;

pub(crate) use draw::{file_markdown, markdown};
// The Artifacts reader turns an HTML page between Page and Source with the
// document's own control.
pub(super) use draw::face_switch;
pub(crate) use draw::{frame, in_ask};
pub(crate) use outside::web;

#[derive(Default)]
pub(crate) struct State {
    layout: ReaderLayout,
    layout_file: Option<PathBuf>,
    /// Where [`Self::opened`] is kept; none without a configuration folder.
    opened_file: Option<PathBuf>,
    pub(super) home: Option<PathBuf>,
    serial: u64,
    /// Which version of each ask's attachments was opened last, as the
    /// file of that name held it when the app started. Each window adds
    /// what it opens since to its own record ([`Seen`]).
    opened: HashMap<String, HashMap<usize, String>>,
    samples: HashMap<String, Reply>,
    folder_samples: HashMap<
        String,
        Result<alfonso_core::wire::folders::Listing, alfonso_core::wire::folders::Failure>,
    >,
    notes: notes::State,
    /// In tests, every document a read went out for, in order, so a test
    /// outside this module can tell which file a press opened.
    #[cfg(test)]
    pub(crate) reads: Vec<Document>,
    #[cfg(test)]
    folder_reads: Vec<String>,
    #[cfg(test)]
    diff_calls: Option<changes_tests::Calls>,
    #[cfg(test)]
    artifact_calls: Option<cache_tests::Calls>,
    #[cfg(test)]
    pub(crate) outside: Option<Vec<outside::Action>>,
    #[cfg(test)]
    copy_test: Option<outside::CopyTest>,
}

/// What the daemon said and what the person hasn't sent, which together say
/// whom the notes on a document go to and where they are kept.
type Held<'a> = (&'a crate::source::Data, &'a crate::drafts::DraftsFile);

impl State {
    pub(crate) fn load(config: Option<&Path>) -> Self {
        let read = |name| config.and_then(|dir| std::fs::read(dir.join(name)).ok());
        let (layout, layout_file) = resize::load(config, rules::LAYOUT_FILE);
        Self {
            layout,
            layout_file,
            home: dirs::home_dir(),
            opened_file: config.map(|dir| dir.join(OPENED_FILE)),
            opened: read(OPENED_FILE)
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default(),
            ..Self::default()
        }
    }

    pub(crate) fn last(&self, ask: &str, index: usize) -> Option<&str> {
        self.opened.get(ask)?.get(&index).map(String::as_str)
    }
}

/// What one window's document reader keeps between its draws: the width it
/// last drew the reader at, which its keys size from.
#[derive(Default)]
pub(crate) struct Seen {
    /// A draw writes it, so it is a `Cell`.
    width: Cell<f32>,
}

/// Notes that the person opened `document`, in whichever window, when an ask
/// carries it: in a record that outlasts the app, so that a version that comes
/// later is marked as new after a restart, too. Going back to a version that
/// was replaced leaves the newest one the last opened.
fn remember(s: &mut App, document: &Document) {
    let Document::Attachment {
        ask,
        index,
        artifact,
        ..
    } = document
    else {
        return;
    };
    let is_current = |id: &str| {
        let held = s.model.asks.iter().find(|held| held.id == *ask);
        let files = held.into_iter().flat_map(|held| &held.attachments);
        files
            .filter(|file| file.index == *index)
            .any(|file| matches!(&file.what, Attached::File { artifact, .. } if artifact == id))
    };
    if last(s, ask, *index).is_some_and(|last| last == artifact || is_current(last)) {
        return;
    }
    let looks_only = s.windows.iter().any(|window| window.gate.looks_only());
    let is_open = |id: &String| s.model.asks.iter().any(|ask| ask.id == *id);
    let closed = s.model.closed_asks.values().flatten();
    let closed: HashSet<_> = (closed.map(|ask| ask.id.clone()))
        .filter(|id| !is_open(id))
        .collect();
    let documents = &mut *s.documents;
    // A question can leave the list while its computer reconnects. Only a
    // closed one loses its record.
    documents
        .opened
        .retain(|id, _| id == ask || !closed.contains(id));
    let kept = documents.opened.entry(ask.clone()).or_default();
    kept.insert(*index, artifact.clone());
    if let Some(file) = documents.opened_file.as_ref().filter(|_| !looks_only) {
        let bytes = serde_json::to_vec_pretty(&documents.opened).expect("the ids serialize");
        s.saves.save(file, bytes);
    }
}

const OPENED_FILE: &str = "attachments-opened.json";

/// Which version of attachment `index` of ask `ask` the person opened last.
pub(crate) fn last<'a>(s: &'a App, ask: &str, index: usize) -> Option<&'a str> {
    s.documents.last(ask, index)
}

/// The reviews whose answers the person has before them in a document that is
/// open in the window they are in, each with the time of its newest answer:
/// those with an answer that isn't marked as seen yet.
pub(super) fn reviews_read(s: &App) -> Vec<(String, i64)> {
    (s.windows.ids().into_iter())
        .filter(|&id| (s.windows.find(id)).is_some_and(|window| *window.window_active))
        .filter_map(|id| {
            let review = notes::review_in_sight(s, id)?;
            let detail = s.data.reviews.by_id.get(review)?.detail.as_ref()?;
            let replies = detail.notes.iter().flat_map(|note| &note.replies);
            let at = replies
                .filter(|reply| reply.agent)
                .map(|reply| reply.at)
                .max()?;
            let is_new = s.data.seen_reviews.is_new(review, at);
            is_new.then(|| (review.to_owned(), at))
        })
        .collect()
}

/// What the Fonso of `ask` did with its files that the person hasn't seen.
pub(super) fn file_news<'a>(s: &App, ask: &'a Ask) -> FileNews<'a> {
    let last = |index| last(s, &ask.id, index);
    FileNews::of_ask(ask, last, &s.data.seen_reviews)
}

/// The width the window `which` last drew its document reader at.
pub(crate) fn drawn_width(s: &App, which: impl Which) -> f32 {
    s.windows
        .find(which)
        .map_or(0., |window| window.boxes.document.width.get())
}

/// Notes the width a window draws its document reader at.
fn draw_width(s: &crate::state::InWindow, width: f32) {
    s.window().boxes.document.width.set(width);
}

enum Body {
    Reading,
    Say(String, bool),
    /// The file is on another computer, as the words say.
    Elsewhere(String),
    Link(String),
    Markdown(String),
    Source {
        text: std::rc::Rc<str>,
        lines: Arc<[String]>,
        /// How `lines` are drawn.
        rows: std::rc::Rc<rules::source_rows::SourceRows>,
        note: Option<String>,
        row: Option<u32>,
        syntax: OnceCell<std::rc::Rc<crate::source_syntax::SourceSyntax>>,
    },
    Picture {
        bytes: Arc<[u8]>,
        size: Option<(u32, u32)>,
    },
    Changes(Box<changes_view::View>),
    Video(Arc<alfonso_core::wire::page::Bundle>),
    Pdf(Box<crate::panes::pdf::Preview>),
}

impl Body {
    fn source(bytes: &[u8], line: Option<u32>) -> Self {
        let (text, note) = rules::source_text(bytes, line);
        let lines: Arc<[String]> = text
            .split('\n')
            .map(|line| rules::source_rows::drawn_line(line).to_owned())
            .collect();
        Self::Source {
            rows: rules::source_rows::SourceRows::new(&text).into(),
            lines,
            text: text.into(),
            note,
            row: rules::source_row(line),
            syntax: OnceCell::new(),
        }
    }
}

#[derive(Default)]
struct MarkdownFace {
    recipient: notes::Recipient,
    // Keep the full text while showing Source, which can truncate long files.
    formatted: Option<String>,
    line: Option<u32>,
    link: Option<find::LinkedLines>,
}

/// Keep the rendered text and its source map for both Find and note quotes.
/// The reader clears the map when it replaces the Markdown text, not when
/// the person switches between the formatted view and source.
#[derive(Default)]
struct MarkdownCache {
    value: OnceCell<rune_kit::markdown::Rendered>,
    #[cfg(test)]
    builds: Cell<usize>,
}

impl MarkdownCache {
    fn get(&self, formatted: &str) -> &rune_kit::markdown::Rendered {
        self.value.get_or_init(|| {
            #[cfg(test)]
            self.builds.set(self.builds.get() + 1);
            rune_kit::markdown::Rendered::new_with(formatted, crate::ui::MARKDOWN_DIALECT)
        })
    }

    fn clear(&mut self) {
        self.value.take();
    }
}

/// The document and the transient state of its view.
pub struct Opened {
    /// A tool call's file is read as source, without probing for a folder.
    call_file: bool,
    call_anchor: Option<rules::line_anchor::Anchor>,
    changed_line: bool,
    /// History keeps the item opened, not transient state such as a shown version.
    pub(crate) original: Document,
    /// The chat pane that opened a card with the pointer, even if another
    /// pane held the keyboard when the person clicked.
    pub(crate) return_to_pane: Option<u64>,
    document: Document,
    serial: u64,
    title: String,
    detail: String,
    screen: RefCell<Screen>,
    started: bool,
    resizing: Option<resize::Drag<Edge, ReaderLayout>>,
    pending: Option<mpsc::Receiver<ReadReply<Reply>>>,
    paired: Option<Box<paired::Opening>>,
    needs_description: bool,
    description: Option<mpsc::Receiver<Option<Described>>>,
    body: Body,
    markdown: Option<MarkdownFace>,
    folder: Option<folder::Opened>,
    probe_folder: bool,
    find: crate::shown::Shown<Option<find::Find>>,
    rendered: MarkdownCache,
    notes: Option<notes::View>,
    /// An older document opened from a question that no longer lists it.
    question_notes: Option<(String, String)>,
    shape: Option<rules::Shape>,
    stored_path: Option<String>,
    source_face: bool,
    picture: picture::State,
    action_error: Option<String>,
    copied: bool,
    file_job: Option<mpsc::Receiver<outside::FileJob>>,
    copy: outside::CopyNotice,
    last_opened: Option<String>,
    compare_from: Option<String>,
    comparison: Option<(ReadSide, ReadSide)>,
    markdown_changes: Option<comparison::View>,
    /// The list of artifacts the reader was opened from, whose arrows step
    /// through it, when it was opened from one.
    pub(crate) listed: Option<listed::Listed>,
    /// The type of the file shown, once a read or a description says it.
    mime: Option<String>,
    /// Another Fonso has or had the question that the file is from
    /// ([`asked_apart`]).
    apart: bool,
}

#[derive(Default)]
struct Screen {
    visible: bool,
    file: Option<VisibleFile>,
    /// When a draw showed the view while its read was still to start, kept
    /// until the poll starts it.
    asked: Option<ReadAsked>,
}

impl Opened {
    /// Notes that the view shows ([`Screen::visible`]), which lets the poll
    /// start its read. While that read is still to start, the view carries
    /// the mark ([`crate::ui::poll_mark`]) that asks at once for the frame
    /// whose poll starts it, keyed by this view: another document opened
    /// here is a new view with a new mark.
    fn shows(&self, window: WindowId) -> Option<rune::El> {
        let mut screen = self.screen.borrow_mut();
        screen.visible = true;
        if self.started {
            return None;
        }
        if screen.asked.is_none() {
            screen.asked = Some(ReadAsked::new(reader_time()));
        }
        let serial = self.serial;
        let key = format!("document-reads-{serial}");
        Some(crate::ui::poll_mark(key, move |s| {
            if s.windows.has(window)
                && let Some(view) = active(s, window).filter(|view| view.serial == serial)
                && let Some(asked) = &mut view.screen.borrow_mut().asked
            {
                asked.woken(reader_time());
            }
        }))
    }
}

#[derive(Default)]
struct ReadSide {
    pending: Option<mpsc::Receiver<ReadReply<Reply>>>,
    reply: Option<Reply>,
}

#[cfg(test)]
impl Opened {
    /// The document it shows.
    pub(super) fn document(&self) -> &Document {
        &self.document
    }
}

impl Opened {
    pub(super) fn notes_escape(&self) -> Option<&'static str> {
        if self.compare_from.is_none() && matches!(self.body, Body::Markdown(_)) {
            self.notes.as_ref()?.escape_action()
        } else {
            None
        }
    }

    pub(crate) fn new(s: &mut App, document: Document) -> Self {
        Self::new_with_held_id(s, document, None)
    }

    pub(super) fn with_question_notes(
        s: &mut App,
        id: String,
        ask: String,
        review: String,
    ) -> Self {
        Self::new_document(s, Document::Artifact { id }, None, Some((ask, review)))
    }

    fn new_with_held_id(s: &mut App, document: Document, held_id: Option<String>) -> Self {
        Self::new_document(s, document, held_id, None)
    }

    fn new_document(
        s: &mut App,
        document: Document,
        held_id: Option<String>,
        question_notes: Option<(String, String)>,
    ) -> Self {
        // A file that a chat on another computer named is never read here,
        // whichever way the reader was asked for it.
        let origin = s.data.document_origin(&document);
        let document = s.data.readable_here(document, &origin);
        let mut view = Self::with_serial(&mut s.documents, document.clone());
        view.apart = asked_apart(&s.data, &document);
        view.question_notes = question_notes;
        let address = read::address(&document, &s.model.asks, view.apart);
        if let Some(id) = held_id.or_else(|| {
            address
                .as_ref()
                .map(|address| address.artifact_id().to_owned())
        }) {
            view.time_artifact(id);
        }
        if let Document::File { path, .. } = &document
            && links::explicit_folder(path)
        {
            view.open_folder(path);
        }
        if let Document::Elsewhere { path, computer } = &document {
            view.started = true;
            view.probe_folder = false;
            view.set_body(Body::Elsewhere(rules::elsewhere(path, computer.as_deref())));
        }
        if let Document::Held { mime, bytes, .. } = &document {
            view.started = true;
            view.show_bytes(
                Some(mime),
                bytes,
                None,
                None,
                (&s.data, &s.drafts),
                &s.model,
            );
        }
        if let Document::ChatFile {
            sha256, mime, name, ..
        } = &document
            && let Some(bytes) = s.chat_files.original(sha256)
        {
            view.started = true;
            view.detail = rules::chat_file_detail(name, mime.as_deref(), Some(bytes.len() as u64));
            view.show_bytes(
                mime.as_deref(),
                &bytes,
                None,
                None,
                (&s.data, &s.drafts),
                &s.model,
            );
        }
        if let Document::Attachment { ask, index, .. } = &document
            && let Some(history) = rules::attachment_history(&document, &s.model.asks)
        {
            view.last_opened = history.initially_compare(&document, last(s, ask, *index));
            view.compare_from = view.last_opened.clone().filter(|_| view.offers_changes());
        }
        if let Some(reply) = cached(&mut s.data, address.as_ref(), &document, &s.model.asks) {
            view.started = true;
            view.needs_description = matches!(document, Document::Artifact { .. })
                && matches!(reply.preview(), Reply::Stored(None, _));
            view.show(reply, (&s.data, &s.drafts), &s.model);
        }
        remember(s, &document);
        view
    }

    fn with_serial(state: &mut State, document: Document) -> Self {
        state.serial += 1;
        let (title, detail) = rules::initial_head(&document);
        Self {
            call_file: false,
            call_anchor: None,
            changed_line: false,
            original: document.clone(),
            return_to_pane: None,
            document,
            serial: state.serial,
            title,
            detail,
            screen: RefCell::default(),
            started: false,
            resizing: None,
            pending: None,
            paired: None,
            needs_description: false,
            description: None,
            body: Body::Reading,
            markdown: None,
            folder: None,
            probe_folder: true,
            find: Default::default(),
            rendered: MarkdownCache::default(),
            notes: None,
            question_notes: None,
            shape: None,
            stored_path: None,
            source_face: false,
            picture: picture::State::default(),
            action_error: None,
            copied: false,
            file_job: None,
            copy: outside::CopyNotice::default(),
            last_opened: None,
            compare_from: None,
            comparison: None,
            markdown_changes: None,
            listed: None,
            mime: None,
            apart: false,
        }
    }

    /// Whether the person can write notes on the text it shows.
    #[cfg(test)]
    pub(in crate::panes) fn takes_notes(&self) -> bool {
        self.notes.is_some()
    }

    fn time_open(&mut self, asks: &[alfonso_core::model::Ask]) {
        if let Some(address) = read::address(&self.document, asks, self.apart) {
            self.time_artifact(address.artifact_id().to_owned());
        }
    }

    fn time_artifact(&mut self, id: String) {
        self.screen.get_mut().file = Some(VisibleFile::new(id, reader_time()));
    }

    fn describe(&mut self, described: Described) {
        if let Document::Attachment {
            title,
            mime,
            source_path,
            ..
        } = &mut self.document
        {
            *title = described.title.clone();
            *mime = Some(described.mime.clone());
            *source_path = described.source_path.clone();
        }
        self.stored_path = described.source_path;
        // A prefetch with no name can still draw the text before we learn
        // its extension. Only the colours depend on it, not the reading place.
        if self.title != described.title
            && let Body::Source { syntax, .. } = &mut self.body
        {
            syntax.take();
        }
        self.title = described.title;
        self.mime = Some(described.mime.clone());
        self.detail = rules::stored_detail(
            &described.kind,
            &self.title,
            &described.mime,
            described.byte_count,
        );
        self.copy.check = true;
    }

    /// Whether the file is on another computer, so that nothing but its path
    /// is had here.
    fn is_elsewhere(&self) -> bool {
        matches!(self.document, Document::Elsewhere { .. })
    }

    /// Where Prefrontal finds the page the reader shows, when it shows an
    /// HTML page: a question's attachment, a page a chat links to, or an
    /// artifact whose name or type says it is one.
    pub(super) fn page_source(&self) -> Option<alfonso_core::wire::page::Source> {
        // A page is asked for by its question, which the module that keeps the file
        // refuses for one that another Fonso has. The reader shows its source.
        if self.call_file || self.is_paired_persona() || self.apart {
            return None;
        }
        rules::page_source_named(&self.document, &self.title, self.mime.as_deref())
    }

    /// Whether the reader offers what changed between the file's versions. A
    /// picture has no changes to show. A page is read as the page: what changed in
    /// its HTML belongs to its source.
    fn offers_changes(&self) -> bool {
        rules::compares_as_text(&self.document)
            && (self.source_face || self.page_source().is_none())
    }

    fn show(&mut self, reply: Reply, data: Held<'_>, model: &alfonso_core::model::Model) {
        match reply {
            Reply::Sourced(original, reply) => {
                self.copy.original = Some(original);
                self.copy.check = true;
                self.show(*reply, data, model);
            }
            Reply::Failed(words, retry) => self.set_body(Body::Say(words, retry)),
            Reply::Folder => {
                if let Document::File { path, .. } = &self.document {
                    self.open_folder(&path.clone());
                }
            }
            Reply::Link(link) => {
                self.title = link.title;
                self.detail = rules::LINK.into();
                self.set_body(match link.url.filter(|url| rules::web_address(url)) {
                    Some(url) => Body::Link(url),
                    None => Body::Say(rules::NOT_WEB.into(), false),
                });
            }
            Reply::File(bytes) => {
                let Document::File { path, line, .. } = &self.document else {
                    return;
                };
                self.detail = rules::file_detail(path, bytes.len() as u64);
                if self.call_file {
                    self.show_call_file(&bytes, *line);
                    return;
                }
                self.show_bytes(None, &bytes, Some(&bytes), *line, data, model);
            }
            Reply::ChatFile(mime, bytes) => {
                let Document::ChatFile { name, .. } = &self.document else {
                    return;
                };
                self.detail = rules::chat_file_detail(name, Some(&mime), Some(bytes.len() as u64));
                let bytes = Arc::new(bytes);
                self.show_bytes(Some(&mime), &bytes, Some(&bytes), None, data, model);
            }
            Reply::Stored(described, content) => {
                let size = match &content {
                    Content::Bytes { bytes, .. } => Some(bytes.len() as u64),
                    Content::TooLarge { size, .. } => Some(*size),
                    _ => None,
                };
                if let Some(mut described) = described {
                    described.byte_count = described.byte_count.or(size);
                    self.describe(described);
                } else if let Content::Bytes { mime, .. } = &content {
                    self.detail = rules::stored_detail("file", &self.title, mime, size);
                }
                match content {
                    Content::Bytes { mime, bytes, .. } => {
                        self.show_bytes(Some(&mime), &bytes, Some(&bytes), None, data, model)
                    }
                    Content::TooLarge { size, .. } => {
                        self.set_body(Body::Say(rules::too_large(size), false))
                    }
                    Content::Failed { reason, .. } => self.set_body(Body::Say(reason, true)),
                    Content::Reading => {}
                }
            }
        }
    }

    fn show_call_file(&mut self, bytes: &[u8], line: Option<u32>) {
        let shape = rules::call_file_shape(
            &self.title,
            bytes,
            self.call_anchor
                .as_ref()
                .is_some_and(rules::line_anchor::Anchor::expects_replacement),
        );
        let body = match &shape {
            rules::Shape::Image(_) => Body::Picture {
                bytes: Arc::from(bytes),
                size: alfonso_core::attachments::pixel_size(bytes),
            },
            rules::Shape::Source | rules::Shape::Markdown => {
                let located = self.call_anchor.as_ref().map(|anchor| anchor.locate(bytes));
                self.changed_line = located.is_some_and(|(_, changed)| changed);
                Body::source(bytes, located.map(|(line, _)| line).or(line))
            }
            rules::Shape::Unknown(words) => Body::Say(words.clone(), false),
            // These previews run a player or renderer. A call's page opens
            // text, not the programs a file could normally be read with.
            rules::Shape::Pdf | rules::Shape::Video(_) => {
                Body::Say(rules::not_text(bytes.len() as u64), false)
            }
        };
        self.shape = Some(shape);
        self.set_body(body);
    }

    fn byte_shape(&self, mime: Option<&str>, bytes: &[u8]) -> rules::Shape {
        rules::reader_shape(
            &self.document,
            &self.title,
            self.mime.as_deref(),
            mime,
            bytes,
        )
    }

    /// Shows `bytes`, which `shared` holds when the read handed them over
    /// shared: a PDF preview keeps those rather than a copy.
    fn show_bytes(
        &mut self,
        mime: Option<&str>,
        bytes: &[u8],
        shared: Option<&Arc<Vec<u8>>>,
        line: Option<u32>,
        data: Held<'_>,
        model: &alfonso_core::model::Model,
    ) {
        if matches!(self.document, Document::Changes { .. }) {
            self.set_body(match changes_view::View::from_bytes(self.serial, bytes) {
                Ok(view) => Body::Changes(Box::new(view)),
                Err(words) => Body::Say(words.into(), false),
            });
            return;
        }
        let shape = self.byte_shape(mime, bytes);
        if let Some(mime) = mime {
            self.mime = Some(mime.to_owned());
        }
        self.notes = if shape == rules::Shape::Markdown && !self.is_paired_persona() && !self.apart
        {
            match (&self.document, &self.question_notes) {
                (Document::Artifact { id }, Some((ask, review))) => Some(
                    notes::View::for_question((ask, id, review), self.serial, bytes, data, model),
                ),
                _ => notes::View::new(&self.document, self.serial, bytes, data, model),
            }
        } else {
            None
        };
        let body = match &shape {
            rules::Shape::Image(_) => Body::Picture {
                bytes: Arc::from(bytes),
                size: alfonso_core::attachments::pixel_size(bytes),
            },
            rules::Shape::Markdown => {
                self.show_markdown(bytes, line);
                self.shape = Some(shape);
                return;
            }
            rules::Shape::Source => Body::source(bytes, line),
            rules::Shape::Unknown(words) => Body::Say(words.clone(), false),
            rules::Shape::Video(mime) => Body::Video(Arc::new(
                alfonso_core::wire::page::Bundle::video(mime, bytes.to_vec()),
            )),
            // Every document reader offers Open in… in its header.
            rules::Shape::Pdf => Body::Pdf(Box::new(crate::panes::pdf::Preview::new(
                self.serial,
                shared.cloned().unwrap_or_else(|| Arc::new(bytes.to_vec())),
                true,
            ))),
        };
        if self.markdown.take().is_some() {
            self.rendered.clear();
        }
        self.set_body(body);
        self.shape = Some(shape);
    }

    fn show_markdown(&mut self, bytes: &[u8], line: Option<u32>) {
        let source = String::from_utf8_lossy(bytes).into_owned();
        let previous = match &self.body {
            Body::Markdown(text) => Some(text.as_str()),
            Body::Source { .. } => self
                .markdown
                .as_ref()
                .and_then(|face| face.formatted.as_deref()),
            _ => None,
        };
        let changed = previous != Some(source.as_str());
        if changed {
            self.rendered.clear();
        }
        let last = match &self.document {
            Document::File { last_line, .. } => *last_line,
            _ => None,
        };
        let mut markdown = MarkdownFace {
            line,
            link: line
                .and_then(|first| find::LinkedLines::new(&source, first, last, &self.rendered)),
            ..MarkdownFace::default()
        };
        let body = if line.is_some() && markdown.link.is_none() {
            markdown.formatted = Some(source);
            Body::source(bytes, line)
        } else {
            Body::Markdown(source)
        };
        let switched_face =
            matches!(self.body, Body::Markdown(_)) != matches!(body, Body::Markdown(_));
        self.markdown = Some(markdown);
        self.body = body;
        if changed || switched_face {
            self.refresh_find();
        }
    }

    fn markdown_source(&self) -> Option<bool> {
        let markdown = self.markdown.as_ref()?;
        (self.compare_from.is_none()
            && matches!(self.body, Body::Markdown(_) | Body::Source { .. }))
        .then_some(markdown.formatted.is_some())
    }

    fn pick_markdown_face(&mut self, source: bool, tx: &mut Tx) {
        let Some(markdown) = &mut self.markdown else {
            return;
        };
        let body = if source {
            let Body::Markdown(text) = &mut self.body else {
                return;
            };
            let body = Body::source(text.as_bytes(), markdown.line);
            markdown.formatted = Some(std::mem::take(text));
            body
        } else {
            let Some(text) = markdown.formatted.take() else {
                return;
            };
            Body::Markdown(text)
        };
        if let Some(link) = &mut markdown.link {
            link.marks.clear();
        }
        if self.find.is_some() {
            *self.find = None;
        }
        self.body = body;
        self.reveal_find(tx);
    }

    fn set_body(&mut self, body: Body) {
        let same_text = match (&self.body, &body) {
            (Body::Markdown(a), Body::Markdown(b)) => a == b,
            (Body::Source { text: a, .. }, Body::Source { text: b, .. }) => a == b,
            _ => false,
        };
        self.body = body;
        if !same_text {
            self.rendered.clear();
            self.refresh_find();
        }
    }
}

fn active(s: &App, which: impl Which) -> Option<&Opened> {
    opened_in(s.windows.get(which).dialog.as_ref()?)
}

fn opened_in(dialog: &Dialog) -> Option<&Opened> {
    match dialog {
        Dialog::Document(opened) => Some(opened),
        Dialog::Ask(opened) => opened.document.as_ref(),
        _ => None,
    }
}

/// Whether the document `dialog` shows holds a reply that is still being
/// written.
pub(crate) fn writes_a_reply(dialog: &Dialog) -> bool {
    opened_in(dialog)
        .and_then(|opened| opened.notes.as_ref())
        .is_some_and(notes::View::writes_a_reply)
}

fn active_mut(dialog: &mut Option<Dialog>) -> Option<&mut Opened> {
    opened_mut(dialog.as_mut()?)
}

fn opened_mut(dialog: &mut Dialog) -> Option<&mut Opened> {
    match dialog {
        Dialog::Document(opened) => Some(opened),
        Dialog::Ask(opened) => opened.document.as_mut(),
        _ => None,
    }
}

/// A PDF preview in a dialog that another dialog covers is out of sight: it
/// lets go of its requests until its dialog is on top again.
fn hide_covered_previews(s: &mut App, which: impl Which) -> bool {
    let covered = &mut s.windows.get_mut(which).covered_dialogs;
    let mut changed = false;
    crate::shown::Shown::apply(covered, |dialogs| {
        for (dialog, _) in dialogs {
            if let Some(Opened {
                body: Body::Pdf(preview),
                ..
            }) = opened_mut(dialog)
            {
                changed |= preview.poll(&mut s.pdf, false, 0.);
            }
        }
        changed
    });
    changed
}

/// Where the document reader keeps its PDF preview: the body of the window's
/// active reader, while it still shows that preview.
pub(super) const PDF: crate::panes::pdf::Place = crate::panes::pdf::Place {
    find: pdf_preview,
    touch: |s, tx| {
        let _ = &mut *s.windows.get_mut(tx.window_key()).dialog;
    },
};

fn pdf_preview<'a>(
    s: &'a mut App,
    tx: &Tx,
    key: u64,
) -> Option<&'a mut crate::panes::pdf::Preview> {
    let dialog = crate::shown::Shown::quiet(&mut s.windows.get_mut(tx.window_key()).dialog);
    match &mut active_mut(dialog)?.body {
        Body::Pdf(preview) if preview.key() == key => Some(preview),
        _ => None,
    }
}

/// The PDF preview the window `which`'s active reader shows, for tests.
#[cfg(test)]
pub(crate) fn pdf_in(s: &App, which: impl Which) -> Option<&crate::panes::pdf::Preview> {
    match &active(s, which)?.body {
        Body::Pdf(preview) => Some(preview),
        _ => None,
    }
}

/// Whether a file a person opened, in any window, is still being read.
pub(crate) fn any_reading(s: &App) -> bool {
    s.windows
        .ids()
        .into_iter()
        .any(|window| active(s, window).is_some_and(|view| view.pending.is_some()))
}

/// The frame of `window` has drawn: a file viewer there whose picture a
/// poll saw decoded logs its open now.
pub(crate) fn frame_drawn(s: &App, window: impl Which) {
    if let Some(opened) = active(s, window)
        && let Some(file) = &mut opened.screen.borrow_mut().file
    {
        file.frame_drawn();
    }
}

pub(crate) fn edges(
    window: WindowId,
    width: f32,
    placement: rules::Placement,
) -> Option<[rune::El; 2]> {
    placement.has_edges().then(|| {
        resize::edges(
            ["reader-edge-left", "reader-edge-right"],
            move |s, edge, event| {
                let Some(Dialog::Document(view)) = &mut *s.windows.get_mut(window).dialog else {
                    return;
                };
                let docs = &mut s.documents;
                if let Some(change) = resize::Drag::follow(
                    &mut view.resizing,
                    &mut docs.layout,
                    (edge, width),
                    event,
                    |before, span, dx| before.with_width(edge.width(span, dx)),
                    |_| ReaderLayout::default(),
                    true,
                ) {
                    resize::save(
                        &s.saves,
                        &docs.layout,
                        docs.layout_file.as_deref(),
                        change,
                        s.windows.get(window).gate.looks_only(),
                    );
                }
            },
        )
    })
}

pub(crate) fn resize_key(s: &mut App, which: impl Which, event: &KeyEvent) -> bool {
    let Some(key) = resize::width_key(event) else {
        return false;
    };
    let Some(Dialog::Document(_)) = &*s.windows.get(which).dialog else {
        return false;
    };
    let width = drawn_width(s, which);
    let docs = &mut s.documents;
    docs.layout = ReaderLayout {
        width: key.choice(width),
    };
    resize::save(
        &s.saves,
        &docs.layout,
        docs.layout_file.as_deref(),
        WidthChange::Commit,
        s.windows.get(which).gate.looks_only(),
    );
    true
}

/// It opens in the window `tx` runs in; with no `Tx`, a scene's or a
/// test's one window.
pub(crate) fn open(s: &mut App, document: Document, tx: Option<&mut Tx>) {
    open_with_artifact(s, document, None, tx);
}

fn open_with_artifact(s: &mut App, document: Document, id: Option<String>, tx: Option<&mut Tx>) {
    let window = match tx.as_deref() {
        Some(tx) => s.windows.id_of(tx.window_key()),
        None => s.windows.first_id(),
    };
    let view = Opened::new_with_held_id(s, document, id);
    cover(s, window, view, tx);
}

fn cover(s: &mut App, window: WindowId, view: Opened, tx: Option<&mut Tx>) {
    s.cover_with_reader(
        window,
        Dialog::Document(Box::new(view)),
        tx.as_ref().and_then(|tx| tx.focused()).map(str::to_owned),
    );
    if let Some(tx) = tx {
        tx.instant();
        crate::ui::focus(tx, SURFACE);
    }
}

/// A tool page has already checked that the path is absolute and is on this
/// computer. Send it through the reader's existing local file read only.
pub(crate) fn open_call_file(
    s: &mut App,
    path: String,
    anchor: Option<rules::line_anchor::Anchor>,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let view = call_file_reader(s, path, anchor);
    cover(s, window, view, Some(tx));
}

fn call_file_reader(
    s: &mut App,
    path: String,
    anchor: Option<rules::line_anchor::Anchor>,
) -> Opened {
    let document = Document::File {
        path,
        line: anchor.as_ref().map(|anchor| anchor.line),
        last_line: None,
        from: None,
    };
    let mut view = Opened::with_serial(&mut s.documents, document);
    view.call_file = true;
    view.call_anchor = anchor;
    view.probe_folder = false;
    view
}

/// Open a file whose bytes are already held, returning to the covered
/// page or dialog when the reader is closed.
pub(crate) fn open_held_artifact(s: &mut App, document: Document, id: String, tx: &mut Tx) {
    open_with_artifact(s, document, Some(id), Some(tx));
}

/// Opens the change card in the reader; the reader's poll starts its read.
pub(crate) fn open_changes(
    s: &mut App,
    media: &alfonso_core::wire::transcript::SayMedia,
    return_to_pane: Option<u64>,
    tx: &mut Tx,
) {
    open(
        s,
        Document::Changes {
            media: Box::new(media.clone()),
        },
        Some(tx),
    );
    if let Some(view) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) {
        view.return_to_pane = return_to_pane;
    }
}

/// Opens the link `href`, which stands in words from `origin`. A caller says
/// all it knows of whose words they are: a path in them is on the computer
/// they come from.
pub(crate) fn open_link(
    s: &mut App,
    href: &str,
    origin: LinkOrigin,
    folder: Option<&str>,
    tx: &mut Tx,
) {
    let target = folder
        .and_then(|folder| links::beside(href, folder))
        .unwrap_or_else(|| links::target(href));
    match target {
        Target::Web(url) => web(s, url, tx),
        Target::Ask(id) => {
            crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        }
        Target::File {
            path,
            line,
            last_line,
        } => open_file(s, path, (line, last_line), origin, tx),
        Target::Artifact(id) => open(s, Document::Artifact { id }, Some(tx)),
        Target::Work(id) => {
            use crate::dialog::work::lookup;
            let origin = lookup::session_agent(s, origin.chat.as_ref()).map(str::to_owned);
            lookup::open(
                s,
                origin.as_deref(),
                lookup::Target::Item(&id),
                lookup::Place::Link,
                tx,
            );
        }
        Target::Other => {}
    }
}

/// Opens the file at `path`, which words from `origin` name, or says that it
/// is on another computer.
pub(crate) fn open_file(
    s: &mut App,
    path: String,
    (line, last_line): (Option<u32>, Option<u32>),
    origin: LinkOrigin,
    tx: &mut Tx,
) {
    let file = Document::File {
        path,
        line,
        last_line,
        // A quick session has no Fonso that a note on the file could go to,
        // and no other module knows it by the name its chat has here.
        from: origin
            .chat
            .clone()
            .filter(|chat| listed_computer(chat).is_none()),
    };
    let document = s.data.readable_here(file, &origin);
    open(s, document, Some(tx));
}

/// Whose words the document in the window `tx` runs in is.
fn shown_origin(s: &App, tx: &Tx) -> LinkOrigin {
    match &*s.windows.get(tx.window_key()).dialog {
        Some(Dialog::Ask(asked)) => crate::panes::ask_dialog::origin(s, asked),
        Some(dialog) => opened_in(dialog).map_or_else(LinkOrigin::default, |view| {
            s.data.document_origin(&view.document)
        }),
        None => LinkOrigin::default(),
    }
}

fn sample_key(document: &Document) -> String {
    match document {
        Document::File { path, .. } => path.clone(),
        Document::Attachment { artifact, .. } | Document::Artifact { id: artifact } => {
            artifact.clone()
        }
        Document::Changes { media } => media.artifact.clone().unwrap_or_default(),
        Document::ChatFile { sha256, .. } => sha256.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
pub(crate) fn sample_artifact(s: &mut App, id: &str, described: Described, content: Content) {
    s.documents
        .samples
        .insert(id.to_owned(), Reply::Stored(Some(described), content));
}

fn cached(
    data: &mut crate::source::Data,
    address: Option<&alfonso_core::wire::artifacts::Address>,
    document: &Document,
    asks: &[alfonso_core::model::Ask],
) -> Option<Reply> {
    let id = address?.artifact_id();
    let files = &mut crate::shown::Shown::quiet(&mut data.artifacts).content;
    let (content, mut described) = files.open(id)?;
    // A read ahead can populate the cache before the question is opened.
    // Match the exact file, never the position of a possibly revised attachment.
    if described.is_none()
        && let Some(file) = files.original(id)
    {
        described = match document {
            Document::Artifact { .. } => asks.iter().find_map(|ask| {
                let index = ask.attachments.iter().position(|a| {
                    matches!(&a.what,
                    alfonso_core::model::Attached::File { artifact, .. } if artifact == id)
                })?;
                read::attachment_description(&rules::attachment_at(ask, index)?, file)
            }),
            _ => read::attachment_description(document, file),
        };
        if let Some(description) = described.as_ref() {
            files.describe(id, description.clone());
        }
    }
    let original = files.original(id).cloned().map(read::Original::Stored);
    Some(Reply::Stored(described, content).with_original(original))
}

/// Whether `document` is a file of a question that another Fonso has or had. The
/// person reads it, and has nobody to send a note on it to.
fn asked_apart(data: &crate::source::Data, document: &Document) -> bool {
    matches!(document, Document::Attachment { ask, .. } if data.ask_is_apart(ask))
}

fn request(
    state: &mut State,
    live: Option<&crate::source::Live>,
    data: &mut crate::source::Data,
    asks: &[alfonso_core::model::Ask],
    document: &Document,
    probe_folder: bool,
) -> ReadSide {
    let address = read::address(document, asks, asked_apart(data, document));
    if let Some(reply) = cached(data, address.as_ref(), document, asks) {
        return ReadSide {
            pending: None,
            reply: Some(reply),
        };
    }
    if matches!(document, Document::Changes { media } if media.artifact.is_none()) {
        return ReadSide {
            pending: None,
            reply: Some(Reply::Failed(changes_view::rules::NO_DIFF.into(), false)),
        };
    }
    #[cfg(test)]
    state.reads.push(document.clone());
    #[cfg(test)]
    if let (Some(calls), Some(address)) = (&mut state.artifact_calls, &address) {
        let reply = read::stored_reply(calls.read(address), None, document, |read, description| {
            data.keep_document_content(&read, description);
        });
        return ReadSide {
            pending: None,
            reply: Some(reply),
        };
    }
    #[cfg(test)]
    if let Document::Changes { media } = document
        && let Some(calls) = &mut state.diff_calls
    {
        return calls.start(media.artifact.clone().unwrap());
    }
    if let Some(live) = live {
        let conn = live.document_conn(data, document);
        let stored = live.files_conn(data, data.document_computer(document));
        let pending = live.read_document(document.clone(), address, conn, stored, probe_folder);
        return ReadSide {
            reply: pending.is_none().then(Reply::absent),
            pending,
        };
    }
    ReadSide {
        pending: None,
        reply: Some(
            state
                .samples
                .get(&sample_key(document))
                .cloned()
                .unwrap_or_else(Reply::absent),
        ),
    }
}

fn take(rx: &mut Option<mpsc::Receiver<ReadReply<Reply>>>) -> Option<ReadReply<Reply>> {
    let reply = match rx.as_ref()?.try_recv() {
        Ok(reply) => reply,
        Err(mpsc::TryRecvError::Empty) => return None,
        Err(mpsc::TryRecvError::Disconnected) => ReadReply {
            value: Reply::absent(),
            span: None,
        },
    };
    *rx = None;
    Some(reply)
}

/// Takes read completions, and starts only the read the visible view asked for.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let covered_changed =
        hide_covered_previews(s, tx.window_key()) | paired::discard_covered(s, tx.window_key());
    let notes_landed = notes::land(s, tx.window_key());
    if active(s, tx.window_key()).is_some_and(Opened::is_paired_persona) {
        return paired::poll(s, tx) || notes_landed || covered_changed;
    }
    let wake = s.poll_waker();
    // Receivers and pending requests are private. Only a change to the
    // reading should rebuild the dialog and the views that depend on it.
    let Some(view) = active_mut(crate::shown::Shown::quiet(
        &mut s.windows.get_mut(tx.window_key()).dialog,
    )) else {
        return notes_landed || covered_changed;
    };
    let mut changed = false;
    if let Some(file) = &mut view.screen.get_mut().file {
        file.poll_picture(&s.picture_decodes);
    }
    // The full-size tiled decode uses its own worker rather than the image cache.
    changed |= picture::settle(view);
    changed |= folder::poll(view, &mut s.documents, s.live.as_ref(), &mut s.data, tx);
    if view.screen.get_mut().visible && !view.started {
        view.started = true;
        let read = request(
            &mut s.documents,
            s.live.as_ref(),
            &mut s.data,
            &s.model.asks,
            &view.document,
            view.probe_folder,
        );
        view.pending = read.pending;
        if let Some(asked) = view.screen.get_mut().asked.take()
            && view.pending.is_some()
            && let Some(file) = &view.screen.get_mut().file
        {
            asked.sent(&file.id, reader_time());
        }
        if let Some(reply) = read.reply {
            view.needs_description = matches!(view.document, Document::Artifact { .. })
                && matches!(reply.preview(), Reply::Stored(None, Content::Bytes { .. }));
            view.show(reply, (&s.data, &s.drafts), &s.model);
            view.reveal_find(tx);
            changed = true;
        }
    }
    if let Some(reply) = take(&mut view.pending) {
        if let Some(file) = &mut view.screen.get_mut().file {
            file.read = reply.span;
        }
        view.show(reply.value, (&s.data, &s.drafts), &s.model);
        view.reveal_find(tx);
        if let (Document::ChatFile { sha256, .. }, Body::Picture { bytes, .. }) =
            (&view.document, &view.body)
        {
            s.chat_files.reader_picture(sha256, bytes);
        }
        changed = true;
    }
    if let (Document::Artifact { id }, Body::Picture { bytes, .. }) = (&view.document, &view.body) {
        let mime = view.mime.as_deref().unwrap_or_default();
        crate::shown::Shown::quiet(&mut s.chat_files)
            .by_artifact
            .opened(id, mime, bytes, wake);
    }
    if let Document::Artifact { id } = &view.document {
        if view.screen.get_mut().visible && std::mem::take(&mut view.needs_description) {
            view.description = s
                .live
                .as_ref()
                .and_then(|live| live.describe_document(&s.data, id.clone()));
        }
        if let Some(pending) = &view.description {
            match pending.try_recv() {
                Ok(reply) => {
                    view.description = None;
                    if let Some(description) = reply {
                        let held = crate::shown::Shown::quiet(&mut s.data.artifacts);
                        let content = held.content.get(id).cloned();
                        held.content.describe(id, description.clone());
                        view.describe(description);
                        if let Some(Content::Bytes { mime, bytes, .. }) = content
                            && view.shape.as_ref() != Some(&view.byte_shape(Some(&mime), &bytes))
                        {
                            view.show_bytes(
                                Some(&mime),
                                &bytes,
                                Some(&bytes),
                                None,
                                (&s.data, &s.drafts),
                                &s.model,
                            );
                        }
                        changed = true;
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => view.description = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
    }
    if view.screen.get_mut().visible
        && view.comparison.is_none()
        && let Some(baseline) = &view.compare_from
        && let Some(history) = rules::attachment_history(&view.document, &s.model.asks)
        && let Some(at) = history
            .versions()
            .iter()
            .position(|version| &version.artifact == baseline)
        && let Some(older) = history.version(at)
    {
        let old = request(
            &mut s.documents,
            s.live.as_ref(),
            &mut s.data,
            &s.model.asks,
            &older,
            false,
        );
        let new = request(
            &mut s.documents,
            s.live.as_ref(),
            &mut s.data,
            &s.model.asks,
            &history.current,
            false,
        );
        view.comparison = Some((old, new));
        changed = true;
    }
    if let Some((old, new)) = &mut view.comparison {
        for side in [old, new] {
            if let Some(reply) = take(&mut side.pending) {
                side.reply = Some(reply.value);
                changed = true;
            }
        }
    }
    changed |= notes::recipient(view, &mut s.data, &s.drafts, &s.model);
    changed |= comparison::prepare(view, &s.model.asks, s.clock.zone());
    if let Body::Pdf(preview) = &mut view.body {
        // The dialog on top, in a window on screen: a covered dialog is
        // not the active one (see `hide_covered_previews`).
        changed |= preview.poll(&mut s.pdf, tx.window_visible(), tx.scale());
    }
    if changed {
        let _ = &mut *s.windows.get_mut(tx.window_key()).dialog;
    }
    changed |= notes::poll(s, tx.window_key());
    outside::poll(s, tx) || changed || notes_landed || covered_changed
}

pub(crate) fn key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if folder::key(s, ev, tx) {
        return true;
    }
    if notes_key(s, ev, tx) {
        return true;
    }
    if listed::key(s, ev, tx) {
        return true;
    }
    if let Some(view) = active(s, tx.window_key())
        && let Body::Changes(changes) = &view.body
        && changes.key(ev, tx)
    {
        return true;
    }
    if let Some(command) = find::command(s, ev, tx) {
        find::act(s, command, tx);
        return true;
    }
    let letter = match &ev.key {
        Key::Text(letter) => letter.to_ascii_lowercase(),
        Key::Command(letter) => letter.to_ascii_lowercase().to_string(),
        _ => return false,
    };
    let Some(view) = active(s, tx.window_key()) else {
        return false;
    };
    if !view.is_paired_persona()
        && ev.mods.cmd
        && let Some(command) = rules::file_key(&letter, ev.mods.alt, ev.mods.shift)
    {
        if !tx.key_repeat() {
            outside::file(s, command, None, tx);
        }
        return true;
    }
    if ev.mods != Mods::default() {
        return false;
    }
    let Some(history) = view.attachment_history(&s.model.asks) else {
        return false;
    };
    let Document::Attachment { artifact, .. } = &view.document else {
        return false;
    };
    let comparing = view.compare_from.is_some();
    let selected = view.notes.is_some()
        && tx
            .text_selection()
            .is_some_and(|selection| !selection.text().is_empty());
    if rules::version_keys_held(tx.focus_within("note-fields"), selected, comparing) {
        return false;
    }
    match rules::version_key(&letter, comparing) {
        Some(rules::VersionKey::Older) => select(s, tx.window_key(), history.older(artifact), None),
        Some(rules::VersionKey::Compare) if !view.offers_changes() => return false,
        Some(rules::VersionKey::Compare) => {
            let compare = view
                .compare_from
                .is_none()
                .then(|| history.baseline(&view.document, view.last_opened.as_deref()));
            select(s, tx.window_key(), view.document.clone(), compare);
        }
        Some(_) => {
            let (Some(changes), Some(action)) = (
                view.markdown_changes.as_ref(),
                alfonso_core::markdown_changes::view::Action::from_key(&letter),
            ) else {
                return false;
            };
            changes.act(action, tx);
        }
        None => return false,
    }
    true
}

/// Find shortcuts have to reach the reader even if a field handles the key.
pub(crate) fn before_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let file_shortcut = ev.mods.cmd
        && find::has_focus(tx)
        && matches!(ev.key, Key::Command(c) if rules::file_key(&c.to_ascii_lowercase().to_string(), ev.mods.alt, ev.mods.shift).is_some());
    (find::command(s, ev, tx).is_some() || file_shortcut) && key(s, ev, tx)
}

/// Note keys belong to the active document, including a file beside an ask.
pub(crate) fn notes_key(s: &mut App, ev: &KeyEvent, tx: &mut Tx) -> bool {
    notes::key(s, ev, tx)
}

pub(super) fn picture_has_focus(s: &App, tx: &Tx) -> bool {
    picture::has_focus(s, tx)
}

/// Whether the keyboard is on the paper of the PDF the window's reader
/// shows, where plain Left and Right still change files.
pub(super) fn pdf_has_focus(s: &App, tx: &Tx) -> bool {
    active(s, tx.window_key()).is_some_and(|view| match &view.body {
        Body::Pdf(preview) => preview.has_focus(tx),
        _ => false,
    })
}

fn select(s: &mut App, which: impl Which, document: Document, compare: Option<String>) {
    notes::keep_replies(s, which, notes::Closing::OnTop);
    let window = s.windows.get_mut(which);
    let Some(view) = active_mut(&mut window.dialog) else {
        return;
    };
    if view.is_paired_persona() {
        return;
    }
    let mut opened = None;
    if view.document != document {
        let mut next = Opened::with_serial(&mut s.documents, document);
        next.time_open(&s.model.asks);
        next.original = view.original.clone();
        next.last_opened = view.last_opened.take();
        next.source_face = view.source_face;
        if compare.is_none() {
            next.find = std::mem::take(&mut view.find);
        }
        opened = Some(next.document.clone());
        *view = next;
    }
    if view.compare_from != compare {
        view.comparison = None;
    }
    view.compare_from = compare;
    if view.compare_from.is_some() && view.find.is_some() {
        *view.find = None;
    }
    if let Some(document) = opened {
        remember(s, &document);
    }
}

fn retry(s: &mut App, tx: &mut Tx) {
    if active(s, tx.window_key()).is_some_and(Opened::is_paired_persona) {
        paired::retry(s, tx.window_key());
        return;
    }
    if let Some(view) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) {
        view.started = false;
        view.set_body(Body::Reading);
        view.notes = None;
    }
}
