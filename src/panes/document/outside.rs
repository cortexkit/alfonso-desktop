//! The only path from a document or text link to another app or the clipboard.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::Receiver,
};

use alfonso_core::menus::{self, Row};
use alfonso_core::panes::document::{self as rules, FileCommand, LocalFile};
use alfonso_core::wire::download::{CopyFile, CopyState};
use alfonso_open_with::{self as native, Entry};
use rune::Tx;

use super::{Body, Opened, active, active_mut, read::Original};
use crate::state::Which;
use crate::{menu, state::App};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Web(String),
    File(FileCommand, Option<native::App>),
    Folder(String),
}

pub(crate) enum Finished {
    Apps(Result<Vec<native::App>, String>),
    File(FileCommand, Result<Option<String>, String>),
}

type CheckedCopy = (CopyFile, CopyState);
pub(super) type FileJob = (Finished, Option<CheckedCopy>);

pub(super) struct CopyNotice {
    pub(super) original: Option<Original>,
    pub(super) check: bool,
    source: Option<CopyFile>,
    pending: Option<Receiver<Option<CheckedCopy>>>,
    pub(super) state: CopyState,
}

impl Default for CopyNotice {
    fn default() -> Self {
        Self {
            original: None,
            check: true,
            source: None,
            pending: None,
            state: CopyState::Missing,
        }
    }
}

#[cfg(test)]
#[derive(Clone, Debug)]
pub(super) struct CopyTest {
    pub(super) cache: PathBuf,
    pub(super) opened: std::sync::Arc<std::sync::Mutex<Vec<(FileCommand, PathBuf)>>>,
}

pub(super) fn has_copy(view: &Opened) -> bool {
    !view.is_paired_persona()
        && !matches!(view.body, Body::Link(_))
        && !matches!(
            view.document,
            alfonso_core::history::Document::File { .. }
                | alfonso_core::history::Document::Elsewhere { .. }
        )
        && !matches!(&view.document, alfonso_core::history::Document::Changes { media } if media.artifact.is_none())
}

fn note(view: &Opened, now: i64, zone: alfonso_core::clock::Zone) -> Option<String> {
    if !has_copy(view) {
        return None;
    }
    let words = if let CopyState::Changed(modified) = view.copy.state {
        let when = modified
            .and_then(|at| at.duration_since(std::time::UNIX_EPOCH).ok())
            .and_then(|age| i64::try_from(age.as_millis()).ok())
            .map(|ms| alfonso_core::times::taken_at(ms, now, zone))
            .filter(|words| !words.is_empty());
        match when {
            Some(when) => format!(
                "“Open in…” opens your copy, changed {when}. Your Fonso doesn’t see those changes."
            ),
            None => {
                "“Open in…” opens your changed copy. Your Fonso doesn’t see those changes.".into()
            }
        }
    } else {
        "“Open in…” opens a copy. Your Fonso doesn’t see changes you make in it.".into()
    };
    Some(words)
}

fn outside(s: &mut App, action: Action, tx: &mut Tx) {
    // A scripted click may explore the reader but is not permission to use
    // the computer's browser, file manager, other apps or clipboard.
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    #[cfg(test)]
    if let Some(probe) = &mut s.documents.outside {
        probe.push(action);
        return;
    }
    match action {
        // Any other kind of address could start a program.
        Action::Web(url) if !alfonso_core::link_text::goes_out(&url) => {
            alfonso_core::log_line!("links: an address of another kind was not opened");
        }
        Action::Web(url) => {
            let _ = tx.open_url(&url);
        }
        Action::File(command, app) => start(s, command, app, tx),
        Action::Folder(path) => start_folder(s, tx.window_key(), path),
    }
}

pub(super) fn folder(s: &mut App, path: String, tx: &mut Tx) {
    outside(s, Action::Folder(path), tx);
}

fn start_folder(s: &mut App, which: impl Which, path: String) {
    let (Some(view), Some(live)) = (
        active_mut(&mut s.windows.get_mut(which).dialog),
        s.live.as_ref(),
    ) else {
        return;
    };
    if view.file_job.is_some() {
        return;
    }
    view.action_error = None;
    view.file_job = Some(live.document_task(async move {
        (
            Finished::File(
                FileCommand::OpenInDefaultApp,
                native::open_folder(Path::new(&path))
                    .map(|_| None)
                    .map_err(String::from),
            ),
            None,
        )
    }));
}

pub(crate) fn web(s: &mut App, url: String, tx: &mut Tx) {
    s.windows.get_mut(tx.window_key()).work_search.leave();
    outside(s, Action::Web(url), tx);
}

/// Copies plain text unless this run may not write.
///
/// A window a script drives, a picture drawn with no window, and the review
/// copy must not replace what the person holds in the system clipboard, so
/// every copy to the clipboard in the app goes through here.
pub fn copy_text(s: &App, text: String, tx: &mut Tx) {
    guarded_copy(s, &text.clone(), tx, |tx| tx.copy(text));
}

/// A follow-up that depends on the copy waits for the clipboard’s answer.
/// The answer comes in a later frame, possibly another window's, so `done`
/// is given the window the copy was asked in, and runs only while that
/// window is open.
pub(crate) fn copy_text_then(
    s: &App,
    text: String,
    tx: &mut Tx,
    done: impl FnOnce(&mut App, crate::state::WindowId, Result<(), rune::CopyError>, &mut Tx) + 'static,
) {
    let window = s.windows.id_of(tx.window_key());
    guarded_copy(s, &text.clone(), tx, |tx| {
        tx.copy_then(text, move |s: &mut App, result, tx| {
            if s.windows.has(window) {
                done(s, window, result, tx);
            }
        });
    });
}

fn guarded_copy(s: &App, text: &str, tx: &mut Tx, copy: impl FnOnce(&mut Tx)) {
    if !s.windows.get(tx.window_key()).gate.looks_only() {
        record(text);
        copy(tx);
    }
}

/// Lets a test read back what its presses put on the clipboard.
#[cfg(any(test, feature = "test-support"))]
fn record(text: &str) {
    COPIES.with_borrow_mut(|copies| {
        if let Some(copies) = copies {
            copies.push(text.to_owned());
        }
    });
}

#[cfg(not(any(test, feature = "test-support")))]
fn record(_: &str) {}

#[cfg(any(test, feature = "test-support"))]
thread_local! {
    static COPIES: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(any(test, feature = "test-support"))]
pub fn start_recording_copies() {
    COPIES.with_borrow_mut(|copies| *copies = Some(Vec::new()));
}

#[cfg(any(test, feature = "test-support"))]
pub fn finish_recording_copies() -> Vec<String> {
    COPIES.with_borrow_mut(|copies| {
        copies
            .take()
            .expect("the test started a clipboard recording")
    })
}

pub(crate) fn file(s: &mut App, command: FileCommand, app: Option<native::App>, tx: &mut Tx) {
    let view = active(s, tx.window_key());
    if view.is_some_and(|view| {
        view.is_paired_persona() || (view.is_elsewhere() && !command.copies_path())
    }) {
        return;
    }
    if command == FileCommand::OpenIn {
        // The menu itself stays inside the window and can show its controls
        // even before the computer answers with its list of apps.
        show_menu(s, tx.window_key(), None);
    }
    outside(s, Action::File(command, app), tx);
}

pub(crate) fn file_cache() -> Option<PathBuf> {
    dirs::cache_dir().map(|folder| folder.join("Alfonso").join("files"))
}

fn reader_cache(_s: &super::State) -> Option<PathBuf> {
    #[cfg(test)]
    if let Some(test) = &_s.copy_test {
        return Some(test.cache.clone());
    }
    file_cache()
}

fn start(s: &mut App, command: FileCommand, app: Option<native::App>, tx: &mut Tx) {
    let Some(view) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) else {
        return;
    };
    if view.file_job.is_some() {
        return;
    }
    view.action_error = None;
    if command.copies_path()
        && let Some(path) = rules::original_path(&view.document)
            .or(view.stored_path.as_deref())
            .map(str::to_owned)
    {
        view.copy.check = true;
        match path_text(command, Path::new(&path)) {
            Ok(text) => {
                view.copied = true;
                copy_text(s, text, tx);
            }
            Err(reason) => view.action_error = Some(action_failure(command, reason)),
        }
        return;
    }
    let Some(live) = s.live.as_ref() else {
        return;
    };
    // A check started before the press must not replace the press's newer answer.
    view.copy.pending = None;
    let stored = live.files_conn(&s.data, s.data.document_computer(&view.document));
    let conn = live.document_conn(&mut s.data, &view.document);
    let document = view.document.clone();
    let address = rules::attachment_address(&document, &s.model.asks, view.apart);
    let cache = reader_cache(&s.documents);
    let source = view.copy.source.clone();
    #[cfg(test)]
    let test = s.documents.copy_test.clone();
    view.file_job = Some(live.document_task(async move {
        let file = match source.as_ref().filter(|_| !command.copies_path()) {
            Some(source) => match source.existing(command.copy_choice()) {
                Ok(Some(file)) => Ok(LocalFile::from(file)),
                Ok(None) => {
                    rules::prepare_local_file(
                        document,
                        command,
                        address,
                        cache.as_deref(),
                        stored,
                        conn,
                    )
                    .await
                }
                Err(reason) => Err(reason),
            },
            None => {
                rules::prepare_local_file(
                    document,
                    command,
                    address,
                    cache.as_deref(),
                    stored,
                    conn,
                )
                .await
            }
        };
        let source = file
            .as_ref()
            .ok()
            .and_then(|file| file.source.clone())
            .or(source);
        let copy = source.and_then(|source| source.state().ok().map(|state| (source, state)));
        let path = file.map(|file| file.path);
        #[cfg(test)]
        if let (Some(test), Ok(path)) = (test, &path) {
            if command == FileCommand::OpenIn {
                return (Finished::Apps(Ok(super::scenes::sample_apps())), copy);
            }
            if !command.copies_path() {
                test.opened.lock().unwrap().push((command, path.clone()));
                return (Finished::File(command, Ok(None)), copy);
            }
        }
        (finish(command, path, app.as_ref()), copy)
    }));
}

pub(crate) fn local_file_task(
    s: &App,
    which: impl Which,
    command: FileCommand,
    path: PathBuf,
    app: Option<native::App>,
) -> Option<Receiver<Finished>> {
    if s.windows.get(which).gate.looks_only() {
        return None;
    }
    let live = s.live.as_ref()?;
    Some(live.document_task(async move { finish(command, Ok(path), app.as_ref()) }))
}

fn finish(
    command: FileCommand,
    path: Result<PathBuf, String>,
    app: Option<&native::App>,
) -> Finished {
    if command == FileCommand::OpenIn {
        return Finished::Apps(path.and_then(|path| native::apps(&path).map_err(String::from)));
    }
    Finished::File(
        command,
        path.and_then(|path| run_native(command, path, app)),
    )
}

fn run_native(
    command: FileCommand,
    path: PathBuf,
    app: Option<&native::App>,
) -> Result<Option<String>, String> {
    match command {
        FileCommand::OpenIn => unreachable!(),
        FileCommand::OpenInDefaultApp | FileCommand::OpenOriginal => native::Opener::default()
            .open(&path, app)
            .map(|_| None)
            .map_err(String::from),
        FileCommand::ShowInFolder => native::reveal(&path).map(|_| None).map_err(String::from),
        FileCommand::CopyPath | FileCommand::CopyFolderPath => path_text(command, &path).map(Some),
    }
}

pub(crate) fn path_text(command: FileCommand, path: &Path) -> Result<String, String> {
    let path = if command == FileCommand::CopyFolderPath {
        path.parent()
    } else {
        Some(path)
    };
    path.and_then(Path::to_str)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| rules::COPY_FAILED.into())
}

fn disabled(label: String) -> menu::Item {
    menu::Item {
        label,
        whole: None,
        destructive: false,
        disabled: true,
        pick: Box::new(|_, _| {}),
    }
}

fn menu_anchor(view: &super::Opened) -> String {
    super::find::replacing_field(view)
        .map_or_else(|| super::draw::file_menu_key(view), str::to_owned)
}

pub(super) fn show_menu(
    s: &mut App,
    which: impl Which,
    apps: Option<Result<Vec<native::App>, String>>,
) {
    let Some(view) = active(s, which) else {
        return;
    };
    let copy = note(view, s.model.now, s.zone()).map(|words| (words, view.copy.state.changed()));
    *s.windows.get_mut(which).menu = Some(file_menu(menu_anchor(view), apps, copy, file));
}

pub(crate) fn open_in_menu(
    anchor: String,
    apps: Option<Result<Vec<native::App>, String>>,
    pick: impl Fn(&mut App, FileCommand, Option<native::App>, &mut Tx) + Clone + 'static,
) -> menu::Opened {
    file_menu(anchor, apps, None, pick)
}

fn file_menu(
    anchor: String,
    apps: Option<Result<Vec<native::App>, String>>,
    copy: Option<(String, bool)>,
    pick: impl Fn(&mut App, FileCommand, Option<native::App>, &mut Tx) + Clone + 'static,
) -> menu::Opened {
    let command = |label: String, command, app| {
        let pick = pick.clone();
        menu::Item::action(label, move |s, tx| pick(s, command, app, tx))
    };
    let mut items = Vec::new();
    let loaded = apps.is_some();
    let has_apps = matches!(&apps, Some(Ok(apps)) if !apps.is_empty());
    match apps {
        None => items.push(disabled(rules::FINDING_APPS.into())),
        Some(Err(reason)) => items.push(disabled(rules::file_action_failure(
            rules::APP_LOOKUP_FAILED,
            reason,
            native::PROGRAM_REFUSAL,
        ))),
        Some(Ok(apps)) => {
            for entry in native::menu(&apps) {
                match entry {
                    Entry::App(app) => {
                        let label = if app.is_default {
                            format!("{} · {}", app.name, rules::DEFAULT_APP)
                        } else {
                            app.name.clone()
                        };
                        items.push(command(label, FileCommand::OpenInDefaultApp, Some(app)));
                    }
                    Entry::Empty => items.push(disabled(rules::NO_APP.into())),
                    Entry::Separator | Entry::Reveal | Entry::CopyPath => {}
                }
            }
        }
    }
    let mut separators = Vec::new();
    for row in menus::open_in_file(has_apps) {
        match row {
            Row::Command(action) => items.push(command(action.label().into(), action, None)),
            Row::Separator => separators.push(items.len()),
            _ => unreachable!("file commands are plain menu items"),
        }
    }
    if loaded && copy.as_ref().is_some_and(|(_, changed)| *changed) {
        separators.push(items.len());
        let open = FileCommand::OpenOriginal;
        items.push(command(open.label().into(), open, None));
    }
    let menu = menu::Opened::new(anchor, FileCommand::OpenIn.label(), items).separators(separators);
    match copy {
        Some((words, _)) => menu.note(words),
        None => menu,
    }
}

pub(super) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    let Some((answer, copy)) = active(s, tx.window_key())
        .and_then(|view| view.file_job.as_ref())
        .and_then(|job| job.try_recv().ok())
    else {
        return poll_copy(s, tx.window_key());
    };
    let view = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog)
        .expect("the reader held the completed file command");
    view.file_job = None;
    if let Some((source, state)) = copy {
        view.copy.source = Some(source);
        view.copy.state = state;
        view.copy.check = false;
    }
    match answer {
        Finished::Apps(apps) => {
            let anchor = menu_anchor(view);
            if s.windows
                .get(tx.window_key())
                .menu
                .as_ref()
                .is_some_and(|menu| menu.anchored_to(&anchor))
            {
                show_menu(s, tx.window_key(), Some(apps));
            }
        }
        Finished::File(_, Ok(Some(path))) => {
            // Mark the copy first: the guarded copy below borrows the app.
            view.copied = true;
            copy_text(s, path, tx);
        }
        Finished::File(_, Ok(None)) => {}
        Finished::File(command, Err(reason)) => {
            view.action_error = Some(action_failure(command, reason));
        }
    }
    true
}

pub(crate) fn refresh_copy(s: &mut App, which: impl Which) {
    let dialog = crate::shown::Shown::quiet(&mut s.windows.get_mut(which).dialog);
    if let Some(view) = active_mut(dialog) {
        view.copy.check = true;
    }
}

fn poll_copy(s: &mut App, which: impl Which) -> bool {
    let window = s.windows.get_mut(which);
    if window.gate.looks_only() {
        return false;
    }
    let Some(view) = active_mut(crate::shown::Shown::quiet(&mut window.dialog)) else {
        return false;
    };
    let mut changed = false;
    if let Some(pending) = &view.copy.pending {
        match pending.try_recv() {
            Ok(answer) => {
                view.copy.pending = None;
                if let Some((source, state)) = answer {
                    view.copy.source = Some(source);
                    changed = view.copy.state != state;
                    view.copy.state = state;
                }
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => view.copy.pending = None,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    if view.copy.check
        && view.copy.pending.is_none()
        && view.file_job.is_none()
        && view.screen.get_mut().visible
        && has_copy(view)
        && let (Some(live), Some(cache)) = (s.live.as_ref(), reader_cache(&s.documents))
    {
        view.copy.check = false;
        let document = view.document.clone();
        let title = view.title.clone();
        let original = view.copy.original.clone();
        let source = view.copy.source.clone();
        view.copy.pending = Some(live.document_task(async move {
            let (stored, chat) = match &original {
                Some(Original::Stored(file)) => (Some(file), None),
                Some(Original::Chat(mime)) => (None, Some(mime.as_str())),
                None => (None, None),
            };
            let source =
                rules::local_copy_source(&document, &cache, &title, stored, chat).or(source)?;
            let state = source.state().ok()?;
            Some((source, state))
        }));
    }
    if changed {
        let _ = &mut *window.dialog;
    }
    changed
}

pub(crate) fn action_failure(command: FileCommand, reason: String) -> String {
    let words = if command.copies_path() {
        rules::COPY_FAILED
    } else {
        rules::OPEN_FAILED
    };
    rules::file_action_failure(words, reason, native::PROGRAM_REFUSAL)
}

#[cfg(test)]
mod clipboard_fence {
    use std::{
        fs,
        path::{Path, PathBuf},
    };

    use crate::palette::fence::{name_in, place, window_sources};

    /// Words and single punctuation marks with their byte offsets, without
    /// whitespace, comments or string and character literals.
    fn tokens(source: &str) -> Vec<(usize, &str)> {
        let mut at = 0;
        let mut out = Vec::new();
        let word = |ch: char| ch.is_alphanumeric() || ch == '_';
        while at < source.len() {
            let rest = &source[at..];
            let ch = rest.chars().next().unwrap();
            if ch.is_whitespace() {
                at += ch.len_utf8();
                continue;
            }
            if rest.starts_with("//") {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            if rest.starts_with("/*") {
                let mut depth = 1;
                let mut end = 2;
                let bytes = rest.as_bytes();
                while depth > 0 && end + 1 < bytes.len() {
                    match &bytes[end..end + 2] {
                        b"/*" => depth += 1,
                        b"*/" => depth -= 1,
                        _ => {
                            end += 1;
                            continue;
                        }
                    }
                    end += 2;
                }
                at += end;
                continue;
            }
            if let Some(len) = string_len(rest) {
                at += len;
                continue;
            }
            if word(ch) {
                let end = rest.find(|c| !word(c)).unwrap_or(rest.len());
                out.push((at, &rest[..end]));
                at += end;
            } else {
                out.push((at, &rest[..ch.len_utf8()]));
                at += ch.len_utf8();
            }
        }
        out
    }

    fn string_len(rest: &str) -> Option<usize> {
        if let Some(body) = rest.strip_prefix('r') {
            let hashes = body.as_bytes().iter().take_while(|&&b| b == b'#').count();
            let body = body[hashes..].strip_prefix('"')?;
            let end = body.find(&format!("\"{}", "#".repeat(hashes)))?;
            return Some(1 + hashes + 1 + end + 1 + hashes);
        }
        if let Some(body) = rest.strip_prefix('\'') {
            // A lifetime has no closing apostrophe; leave it to the word loop.
            let first = body.chars().next()?;
            let after = &body[first.len_utf8()..];
            if first != '\\' && after.starts_with('\'') {
                return Some(1 + first.len_utf8() + 1);
            }
            if first == '\\' {
                let end = after.find('\'')?;
                return Some(1 + first.len_utf8() + end + 1);
            }
            return None;
        }
        let mut escaped = false;
        for (i, ch) in rest.strip_prefix('"')?.char_indices() {
            if !escaped && ch == '"' {
                return Some(1 + i + 1);
            }
            escaped = !escaped && ch == '\\';
        }
        None
    }

    // Skip the attributed item or statement, not the rest of the file. Test
    // modules can sit between production functions.
    fn end_of_test_item(tokens: &[(usize, &str)], mut at: usize) -> usize {
        fn end_of_group(tokens: &[(usize, &str)], start: usize, open: &str, close: &str) -> usize {
            let mut depth = 1;
            for (i, token) in tokens.iter().enumerate().skip(start + 1) {
                if token.1 == open {
                    depth += 1;
                } else if token.1 == close {
                    depth -= 1;
                    if depth == 0 {
                        return i + 1;
                    }
                }
            }
            tokens.len()
        }
        while at < tokens.len() {
            match tokens[at].1 {
                "{" => return end_of_group(tokens, at, "{", "}"),
                ";" | "," => return at + 1,
                "}" => return at,
                "(" => at = end_of_group(tokens, at, "(", ")"),
                "[" => at = end_of_group(tokens, at, "[", "]"),
                _ => at += 1,
            }
        }
        at
    }

    fn walk(root: &(String, PathBuf), dir: &Path, errors: &mut Vec<String>) {
        for entry in fs::read_dir(dir).expect("source directory") {
            let entry = entry.expect("source entry");
            let path = entry.path();
            if path.is_dir() {
                walk(root, &path, errors);
                continue;
            }
            if !path.extension().is_some_and(|ext| ext == "rs") {
                continue;
            }
            let name = name_in(root, &path);
            // This file holds the one guarded clipboard write.
            if name == "panes/document/outside.rs" {
                continue;
            }
            let text = fs::read_to_string(&path).expect("Rust source");
            let tokens = tokens(&text);
            let mut at = 0;
            while at < tokens.len() {
                if ["#", "[", "cfg", "(", "test", ")", "]"]
                    .iter()
                    .enumerate()
                    .all(|(i, &expected)| tokens.get(at + i).is_some_and(|t| t.1 == expected))
                {
                    at = end_of_test_item(&tokens, at + 7);
                    continue;
                }
                // Any method call named `copy`, whatever its receiver is
                // called: Rune's clipboard write is the only such method the
                // app calls, and a transaction under another name must not
                // slip past.
                let direct = tokens[at].1 == "."
                    && tokens.get(at + 1).is_some_and(|t| t.1 == "copy")
                    && tokens.get(at + 2).is_some_and(|t| t.1 == "(");
                if direct {
                    let line = text[..tokens[at].0].bytes().filter(|&b| b == b'\n').count() + 1;
                    errors.push(format!("{}:{line}: writes the clipboard", place(&name)));
                }
                at += 1;
            }
        }
    }

    #[test]
    fn clipboard_copies_go_through_copy_text() {
        let mut errors = Vec::new();
        for root in window_sources(Path::new(env!("CARGO_MANIFEST_DIR"))) {
            walk(&root, &root.1, &mut errors);
        }
        errors.sort();
        assert!(
            errors.is_empty(),
            "copy to the clipboard only through `copy_text` in src/panes/document/outside.rs, which refuses in a run that may not write:\n{}",
            errors.join("\n")
        );
    }
}
