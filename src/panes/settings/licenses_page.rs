//! Settings' Licenses page: the open-source projects inside the app, a row
//! each, and each project's own page with its license texts.
//!
//! The projects come from the distributed notices ([`rules::FILE`]), which
//! Windows also has inside the executable. The first poll that finds a window
//! showing the page reads them on a thread of its own, once.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use alfonso_core::panes::settings::about::SitePage;
use alfonso_core::panes::settings::licenses::{self as rules, Licenses, Project, address_words};
use alfonso_core::panes::settings::navigation::Anchor;
use alfonso_core::panes::settings::{Page, step_row};
use rune::{Cursor, El, GrowthSpec, Key, Tx, col, row};

use super::toolbar::styled;
use super::{
    Edge, about_page, fields, frame, frame_with_divider, go, pages, pick_key, scroll, views,
};
use crate::shown::Shown;
use crate::state::{App, InWindow, WindowId};
use crate::ui::icon;
use crate::ui::scale::{
    CODE_SMALL, S2, S4, S6, S10, S12, S16, SETTINGS_ROW_MIN, SETTINGS_ROW_TITLE, TEXT,
};

/// How tall a project's row is taken to be before it is laid out.
const ROW_PITCH: f32 = 60.;
/// How far an arrow key moves a project's page: three lines of its text.
const SCROLL_STEP: f32 = 48.;

/// The projects as the app holds them.
#[derive(Default)]
pub(crate) struct Held {
    reading: Reading,
    /// The file a test reads in place of the one installed with the app.
    #[cfg(test)]
    pub(super) file: Option<PathBuf>,
}

#[derive(Default)]
enum Reading {
    /// No window has shown the page yet.
    #[default]
    Unread,
    /// The thread reading the file sends once, with none for a file that
    /// can't be read.
    Waiting(Receiver<Option<Licenses>>),
    Read(Rc<Licenses>),
    Failed,
    #[cfg(feature = "test-support")]
    Replay,
}

impl Held {
    pub(super) fn answered(&self) -> bool {
        matches!(self.reading, Reading::Read(_) | Reading::Failed)
    }

    #[cfg(feature = "test-support")]
    pub(super) fn replay(answer: Option<&Self>) -> Self {
        let reading = match answer.map(|held| &held.reading) {
            Some(Reading::Read(licenses)) => Reading::Read(Rc::clone(licenses)),
            Some(Reading::Failed) => Reading::Failed,
            _ => Reading::Replay,
        };
        Self {
            reading,
            #[cfg(test)]
            file: None,
        }
    }
    /// The projects a scene shows, or none for a file that can't be read.
    pub(super) fn sample(licenses: Option<Licenses>) -> Self {
        Self {
            reading: licenses.map_or(Reading::Failed, |held| Reading::Read(Rc::new(held))),
            #[cfg(test)]
            file: None,
        }
    }

    /// Where the file is: inside the app's bundle on macOS, beside the
    /// program elsewhere, and nowhere else.
    fn file(&self) -> Option<PathBuf> {
        #[cfg(test)]
        if let Some(file) = &self.file {
            return Some(file.clone());
        }
        alfonso_own_files::installed(rules::BUNDLE_FOLDER, rules::FILE)
    }
}

pub(super) fn held(s: &App) -> Option<&Rc<Licenses>> {
    match &s.panes.settings.licenses.reading {
        Reading::Read(licenses) => Some(licenses),
        _ => None,
    }
}

/// For a page restored from a window record: None while the licenses file
/// is still being read, else whether it holds `name` at `version`.
pub(super) fn saved_project(s: &App, name: &str, version: &str) -> Option<bool> {
    match &Shown::peek(&s.panes.settings).licenses.reading {
        Reading::Unread | Reading::Waiting(_) => None,
        Reading::Read(licenses) => Some(licenses.position(name, version).is_some()),
        Reading::Failed => Some(false),
        #[cfg(feature = "test-support")]
        Reading::Replay => None,
    }
}

/// Whether some window shows the page, or a project's.
fn in_sight(s: &App) -> bool {
    s.windows.ids().into_iter().any(|window| {
        matches!(views(s, window).page, Page::Licenses | Page::License { .. })
            && super::shows_settings(s, window)
    })
}

/// Has the file read once a window shows the page, and takes what came of
/// it. True when what the page shows changed.
pub(crate) fn poll(s: &mut App) -> bool {
    let reading = &Shown::peek(&s.panes.settings).licenses.reading;
    let next = match reading {
        Reading::Unread if in_sight(s) => {
            let reading = start(s);
            let state = Shown::quiet(&mut s.panes.settings);
            state.licenses.reading = Reading::Waiting(reading);
            return false;
        }
        Reading::Waiting(answer) => match answer.try_recv() {
            Ok(Some(licenses)) => Reading::Read(Rc::new(licenses)),
            Ok(None) | Err(TryRecvError::Disconnected) => Reading::Failed,
            Err(TryRecvError::Empty) => return false,
        },
        _ => return false,
    };
    s.panes.settings.licenses.reading = next;
    true
}

/// Reads and takes apart the file away from the window's thread, and logs
/// why when it can't be shown.
fn start(s: &App) -> Receiver<Option<Licenses>> {
    let (send, answer) = channel();
    let file = Shown::peek(&s.panes.settings).licenses.file();
    let wake = s.poll_waker();
    let reader = std::thread::Builder::new()
        .name("licenses".into())
        .spawn(move || {
            let read = read_notices(file.as_deref(), crate::notices_inside::text());
            let read = read
                .map_err(|why| alfonso_core::log_line!("licenses page: {why}"))
                .ok();
            // The app may have closed meanwhile, which needs no answer.
            let _ = send.send(read);
            if let Some(wake) = wake {
                wake();
            }
        });
    // With no thread the sender is gone, which the next poll takes as a
    // file that can't be read.
    if let Err(why) = reader {
        alfonso_core::log_line!("licenses page: can't start its reader: {why}");
    }
    answer
}

fn read_notices(file: Option<&Path>, inside: Option<&str>) -> Result<Licenses, String> {
    if let Some(file) = file {
        match Licenses::read(file) {
            // A present but invalid file is still reported as unreadable.
            Err(rules::Unreadable::File(error))
                if error.kind() == std::io::ErrorKind::NotFound && inside.is_some() => {}
            read => return read.map_err(|why| format!("{} can’t be read: {why}", file.display())),
        }
    }
    let text = inside.ok_or_else(|| "the app’s own program has no file it can name".to_owned())?;
    Licenses::parse(text).map_err(|why| format!("the built-in notices can’t be read: {why}"))
}

/// What either page shows while there are no projects: nothing until the
/// file is read, then that it couldn't be.
fn without(s: &InWindow) -> El {
    let failed = matches!(s.panes.settings.licenses.reading, Reading::Failed);
    col()
        .w_full()
        .min_w(0.)
        .children(failed.then(|| plain_line(s, rules::FAILED)))
}

pub(super) fn plain_line(s: &InWindow, words: &str) -> El {
    styled(words, TEXT, s.palette.ink_3)
        .min_w(0.)
        .wrap_anywhere()
}

/// The list: a row for each project, built only near sight.
pub(super) fn page(s: &InWindow, pane: u64) -> El {
    let offset = link_count();
    about_page::page(s, pane, projects(s, pane, offset))
}

fn projects(s: &InWindow, pane: u64, offset: usize) -> El {
    let Some(licenses) = held(s).cloned() else {
        return without(s);
    };
    let window = s.id();
    let count = licenses.projects().len();
    col()
        .key(pages::list_key(pane, "licenses"))
        .w_full()
        .min_w(0.)
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            ROW_PITCH,
            move |_: &App, i| pick_key(pane, offset + i).into(),
            move |s, i| {
                #[cfg(test)]
                crate::screen_tests::kept_rows::List::Settings.built();
                frame(
                    project_row(s, window, pane, &licenses.projects()[i], offset + i),
                    Edge::at(i, count),
                    &s.palette,
                )
            },
        )
        // The projects are read once and never change.
        .virtual_rows_version(if offset == 0 { "licenses" } else { "about" })
}

/// One project: its name over its version and license, and the chevron of
/// a row that opens a page.
fn project_row(s: &App, window: WindowId, pane: u64, project: &Project, at: usize) -> El {
    let p = &s.palette;
    let picked = views(s, window).anchor.as_ref() == Some(&project.anchor());
    let detail = project.detail();
    let (across, down) = super::row_room(pane);
    row()
        .role("link")
        .label(format!("{}, {detail}", project.name))
        .cursor(Cursor::Pointer)
        .w_full()
        .min_w(0.)
        .min_h(SETTINGS_ROW_MIN)
        .px(across)
        .py(down)
        .gap(S16)
        .center_y()
        .hover_fill(p.sheet_2)
        .child(
            col()
                .min_w(0.)
                .grow(1.)
                .shrink()
                .gap(S2)
                .child(
                    styled(&project.name, SETTINGS_ROW_TITLE, p.ink)
                        .min_w(0.)
                        .wrap_anywhere(),
                )
                .child(styled(detail, TEXT, p.ink_3).min_w(0.).wrap_anywhere()),
        )
        .child(icon(&crate::icons::CHEVRON_RIGHT, 15., p.ink_4).a11y_hidden())
        .on_press(move |s: &mut App, tx: &mut Tx| activate(s, pane, at, tx))
        .focus_selected(picked)
}

pub(super) fn link_count() -> usize {
    SitePage::ALL.len()
}

/// Where the row a window holds as `anchor` stands on the page.
pub(super) fn position(s: &App, anchor: &Anchor) -> Option<usize> {
    let links = link_count();
    SitePage::ALL[..links]
        .iter()
        .position(|page| page.anchor() == *anchor)
        .or_else(|| held(s)?.anchored(anchor).map(|at| links + at))
}

/// The row of the project whose own page `page` is.
pub(super) fn anchor(s: &App, page: &Page) -> Option<Anchor> {
    let Page::License { name, version } = page else {
        return None;
    };
    let licenses = held(s)?;
    let at = licenses.position(name, version)?;
    Some(licenses.projects()[at].anchor())
}

/// Picks a link or project and brings its row into sight. Moving the pick
/// is no step in the window's history.
fn pick(s: &mut App, pane: u64, at: usize, tx: &mut Tx) {
    let links = link_count();
    let anchor = if at < links {
        Some(SitePage::ALL[at].anchor())
    } else {
        held(s).and_then(|held| Some(held.projects().get(at - links)?.anchor()))
    };
    let Some(anchor) = anchor else {
        return;
    };
    let own = super::views_mut(s, tx.window_key());
    own.picked = Some(at);
    own.anchor = Some(anchor);
    tx.scroll_into_view_in(scroll(pane, "page"), pick_key(pane, at));
}

/// Opens a link or a project's page. A project is picked first so Back
/// finds the window at its row.
pub(super) fn activate(s: &mut App, pane: u64, at: usize, tx: &mut Tx) {
    let links = link_count();
    if at < links {
        pick(s, pane, at, tx);
        about_page::open(s, SitePage::ALL[at], tx);
        return;
    }
    let Some(page) = held(s).and_then(|held| Some(held.projects().get(at - links)?.page())) else {
        return;
    };
    pick(s, pane, at, tx);
    go(s, pane, page, tx);
}

/// The keys of both pages while the pane holds the keyboard. On the list Up
/// and Down pick a row and Return opens it; a project's page has no rows, so
/// the keys move it.
pub(super) fn key(s: &mut App, pane: u64, key: &Key, tx: &mut Tx) -> bool {
    if *super::shown_page(s, tx.window_key()) != Page::Licenses {
        return scroll_by_key(pane, key, tx);
    }
    let picked = views(s, tx.window_key())
        .anchor
        .as_ref()
        .and_then(|anchor| position(s, anchor));
    let count = link_count() + held(s).map_or(0, |held| held.projects().len());
    let step = match key {
        Key::Enter => {
            if let Some(at) = picked
                && !tx.key_repeat()
            {
                activate(s, pane, at, tx);
            }
            return picked.is_some();
        }
        Key::Up => super::rules::Key::Up,
        Key::Down => super::rules::Key::Down,
        _ => return false,
    };
    let Some(next) = step_row(picked, step, count) else {
        return false;
    };
    pick(s, pane, next, tx);
    true
}

fn scroll_by_key(pane: u64, key: &Key, tx: &mut Tx) -> bool {
    let page = scroll(pane, "page");
    match key {
        Key::Up => tx.scroll_by(page, 0., -SCROLL_STEP),
        Key::Down => tx.scroll_by(page, 0., SCROLL_STEP),
        Key::PageUp => tx.scroll_page(page, -1),
        Key::PageDown => tx.scroll_page(page, 1),
        Key::Home => tx.scroll_to_instant(page, 0., 0.),
        Key::End => tx.scroll_to_bottom_instant(page),
        _ => return false,
    }
    true
}

/// What ends a line or a printed page in a text, and shows as nothing.
const BREAKS: [char; 3] = ['\n', '\r', '\u{c}'];

/// The key of a project's `i`th address.
pub(super) fn address_key(pane: u64, i: usize) -> String {
    format!("settings-license-address-{pane}-{i}")
}

/// The key of a project's license texts.
pub(super) fn texts_key(pane: u64) -> String {
    pages::list_key(pane, "license")
}

/// One line of a project's page under its addresses.
struct Line {
    /// Which of the project's texts it belongs to.
    part: usize,
    kind: Kind,
}

enum Kind {
    /// What the file says beside the text, by its place there.
    Note(usize),
    /// A line of the text itself, by its bytes there.
    Text { from: usize, to: usize, edge: Edge },
}

/// Every line of `project`'s texts, in order.
fn lines(project: &Project) -> Vec<Line> {
    let mut lines = Vec::new();
    for (part, held) in project.parts.iter().enumerate() {
        lines.extend((0..held.notes.len()).map(|note| Line {
            part,
            kind: Kind::Note(note),
        }));
        // Empty lines at either end are the file's, not room on the card.
        let text = held.text.trim_end();
        let mut at = text.len() - text.trim_start_matches(BREAKS).len();
        let count = text[at..].split('\n').count();
        for (i, line) in text[at..].split('\n').enumerate() {
            let words = line.trim_start_matches(BREAKS);
            let from = at + line.len() - words.len();
            lines.push(Line {
                part,
                kind: Kind::Text {
                    from,
                    to: from + words.trim_end_matches(BREAKS).len(),
                    edge: Edge::at(i, count),
                },
            });
            at += line.len() + 1;
        }
    }
    lines
}

/// The page of the project `name` at `version`: its version and licenses,
/// its addresses, then each license text on a card under what the file says
/// beside it. Texts run to thousands of lines, so only the ones near sight
/// are built. All of it is one selection.
pub(super) fn project_page(s: &InWindow, pane: u64, name: &str, version: &str) -> El {
    let found = held(s).and_then(|held| Some((held.clone(), held.position(name, version)?)));
    let Some((licenses, at)) = found else {
        return without(s);
    };
    let p = &s.palette;
    let project = &licenses.projects()[at];
    let selectable = !s.window().gate.looks_only();
    let addresses = project.addresses.iter().enumerate().map(|(i, address)| {
        let url = address.clone();
        row().w_full().min_w(0.).child(fields::activate(
            styled(address_words(address), TEXT, p.link_ink)
                .role("link")
                .label(address_words(address))
                .focusable(true)
                .cursor(Cursor::Pointer)
                .min_w(0.)
                .shrink()
                .wrap_anywhere(),
            address_key(pane, i),
            move |s: &mut App, tx| crate::panes::document::web(s, url.clone(), tx),
        ))
    });
    let head = col()
        .w_full()
        .min_w(0.)
        .gap(S4)
        .child(plain_line(s, &project.heading_detail()))
        .children(addresses);
    let lines = Rc::new(lines(project));
    let (copied, copied_lines) = (licenses.clone(), lines.clone());
    let title = project.name.clone();
    let shown = format!("{name}\n{version}");
    let revision = {
        let mut hasher = DefaultHasher::new();
        shown.hash(&mut hasher);
        hasher.finish()
    };
    let key = texts_key(pane);
    let line_name = format!("{key}-line");
    let texts = col()
        .key(key)
        .label(title)
        .w_full()
        .min_w(0.)
        .selection_group(selectable)
        // Tab reaches the text, and the arrows then move and select in it.
        .caret_browsing(selectable)
        .growth(GrowthSpec::default())
        .virtual_rows(
            lines.len(),
            CODE_SMALL.line_height,
            move |_: &App, i| format!("{line_name}-{i}").into(),
            move |s, i| line(s, &licenses.projects()[at], &lines[i], selectable),
        )
        .virtual_rows_version(shown)
        // Without this the copy would leave out a text's empty lines. A
        // project's texts never change, so its name is their revision.
        .virtual_document_copy(revision, move |range| {
            let (start, end) = (range.start(), range.end());
            copied_text(
                &copied.projects()[at],
                &copied_lines,
                (start.row_index(), start.byte_offset()),
                (end.row_index(), end.byte_offset()),
            )
        });
    col().w_full().min_w(0.).gap(S16).child(head).child(texts)
}

impl Line {
    /// The words of the line.
    fn words<'a>(&self, project: &'a Project) -> &'a str {
        let part = &project.parts[self.part];
        match self.kind {
            Kind::Note(at) => &part.notes[at],
            Kind::Text { from, to, .. } => &part.text[from..to],
        }
    }
}

/// The selection from one line and byte to another as it is copied: line by
/// line, the empty ones too, with an empty line between two cards.
fn copied_text(
    project: &Project,
    lines: &[Line],
    (first, from): (usize, usize),
    (last, to): (usize, usize),
) -> Option<String> {
    let mut copied = String::new();
    for (at, line) in lines.iter().enumerate().take(last + 1).skip(first) {
        let words = line.words(project);
        let words = words.get(..if at == last { to } else { words.len() })?;
        if at > first {
            copied.push('\n');
            if line.part != lines[at - 1].part {
                copied.push('\n');
            }
        }
        copied.push_str(words.get(if at == first { from } else { 0 }..)?);
    }
    Some(copied)
}

fn line(s: &App, project: &Project, line: &Line, selectable: bool) -> El {
    let p = &s.palette;
    let words = line.words(project);
    let part = &project.parts[line.part];
    // The room between one text's card and what follows it.
    let above = |first: bool| if first && line.part > 0 { S16 } else { 0. };
    match &line.kind {
        Kind::Note(at) => {
            let last = at + 1 == part.notes.len();
            col()
                .w_full()
                .min_w(0.)
                .pt(above(*at == 0))
                .pb(if last { S6 } else { S2 })
                .child(
                    styled(words, TEXT, p.ink_3)
                        .min_w(0.)
                        .wrap_anywhere()
                        .selectable(selectable),
                )
        }
        Kind::Text { edge, .. } => {
            let words = styled(words, CODE_SMALL, p.ink)
                .w_full()
                .min_w(0.)
                .min_h(CODE_SMALL.line_height)
                .wrap()
                .wrap_anywhere()
                .selectable(selectable);
            let content = col()
                .w_full()
                .min_w(0.)
                .px(S12)
                .pt(if edge.first { S10 } else { 0. })
                .pb(if edge.last { S10 } else { 0. })
                .child(words);
            col()
                .w_full()
                .min_w(0.)
                .pt(above(edge.first && part.notes.is_empty()))
                .child(frame_with_divider(content, *edge, p, rune::el))
        }
    }
}
