//! The folder list shares the document dialog and its file preview.

mod draw;
pub(in crate::panes::document) mod scenes;
#[cfg(all(test, tests_in = "document"))]
mod tests;

use std::{cell::Cell, sync::mpsc};

use alfonso_core::{
    history::Document,
    panes::{
        document::FileCommand,
        folder::{self as rules, Back, Columns, Open},
    },
    wire::folders::{Failure, Listing},
};
use rune::{Key, KeyEvent, Mods, Tx};

use super::{Opened as DocumentView, State, active, active_mut, outside};
use crate::{
    dialog::SURFACE,
    source::{Data, Live},
    state::App,
};

pub(super) use draw::frame;

type Answer = Result<Listing, Failure>;

pub(super) struct Opened {
    model: rules::View,
    visible: Cell<bool>,
    pending: Option<mpsc::Receiver<Answer>>,
    copied: bool,
}

impl DocumentView {
    pub(super) fn open_folder(&mut self, path: &str) {
        self.started = true;
        self.screen.get_mut().visible = false;
        self.folder = Some(Opened {
            model: rules::View::new(path),
            visible: Cell::new(false),
            pending: None,
            copied: false,
        });
    }

    fn folder_file(&mut self, state: &mut State, path: String, line: Option<u32>) {
        let from = match &self.original {
            Document::File { from, .. } => from.clone(),
            _ => None,
        };
        let mut next = Self::with_serial(
            state,
            Document::File {
                path,
                line,
                last_line: None,
                from,
            },
        );
        next.probe_folder = false;
        next.folder = self.folder.take();
        next.original = self.original.clone();
        next.return_to_pane = self.return_to_pane;
        next.resizing = self.resizing.take();
        *self = next;
    }

    fn reset_folder_file(&mut self, state: &mut State) {
        let Some(folder) = &self.folder else { return };
        let path = folder.model.path().to_owned();
        self.folder_file(state, path, None);
        self.started = true;
    }
}

pub(super) fn poll(
    view: &mut DocumentView,
    state: &mut State,
    live: Option<&Live>,
    data: &mut Data,
    tx: &mut Tx,
) -> bool {
    let Some(folder) = &mut view.folder else {
        return false;
    };
    if !folder.visible.get() || !folder.model.waiting() {
        return false;
    }
    let unavailable = || {
        Err(Failure::Other(
            alfonso_core::wire::reconnect::THERE_IS_NO_LINK.into(),
        ))
    };
    let answer = if let Some(pending) = &folder.pending {
        match pending.try_recv() {
            Ok(answer) => answer,
            Err(mpsc::TryRecvError::Disconnected) => unavailable(),
            Err(mpsc::TryRecvError::Empty) => return false,
        }
    } else {
        let path = folder.model.path().to_owned();
        #[cfg(test)]
        state.folder_reads.push(path.clone());
        if let Some(live) = live {
            folder.pending = live.read_folder(data, &view.original, path);
            if folder.pending.is_some() {
                return false;
            }
            unavailable()
        } else {
            state
                .folder_samples
                .get(&path)
                .cloned()
                .unwrap_or_else(unavailable)
        }
    };
    folder.pending = None;
    if answer == Err(Failure::NotAFolder) {
        if let Some(file) = folder.model.replaced_by_file() {
            folder.visible.set(false);
            view.folder_file(state, file, None);
        } else {
            let path = folder.model.path().to_owned();
            let line = match &view.original {
                Document::File { line, .. } => *line,
                _ => None,
            };
            view.folder = None;
            view.folder_file(state, path, line);
        }
        return true;
    }
    let before = folder.model.picked().map(str::to_owned);
    folder.model.land(answer);
    let cursor = folder.model.cursor();
    let file = folder.model.picked().map(str::to_owned);
    if let Some(file) = file.filter(|file| Some(file) != before.as_ref()) {
        view.folder_file(state, file, None);
    }
    if let Some(at) = cursor {
        draw::reveal(at, tx);
    }
    true
}

fn navigate(folder: &mut Opened) {
    folder.visible.set(false);
    folder.pending = None;
    folder.copied = false;
}

fn pick(s: &mut App, at: usize, tx: &mut Tx) {
    let Some(view) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) else {
        return;
    };
    let Some(folder) = &mut view.folder else {
        return;
    };
    match folder.model.open(at) {
        Some(Open::Folder) => {
            navigate(folder);
            view.reset_folder_file(&mut s.documents);
        }
        Some(Open::File(file)) => {
            if !matches!(&view.document, Document::File { path, .. } if path == &file) {
                view.folder_file(&mut s.documents, file, None);
            }
        }
        None => return,
    }
    crate::ui::focus(tx, SURFACE);
}

fn back(s: &mut App, width: f32, tx: &mut Tx) -> bool {
    if active(s, tx.window_key())
        .and_then(|view| view.folder.as_ref())
        .is_none_or(|folder| folder.model.back_target(width) == Back::Nowhere)
    {
        return false;
    }
    let Some(view) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog) else {
        return false;
    };
    let Some(folder) = &mut view.folder else {
        return false;
    };
    match folder.model.back(width) {
        Back::Nowhere => return false,
        Back::List => {
            view.screen.get_mut().visible = false;
            if view.find.is_some() {
                *view.find = None;
            }
            if let Some(at) = folder.model.cursor() {
                draw::reveal(at, tx);
            }
        }
        Back::Parent => {
            navigate(folder);
            view.reset_folder_file(&mut s.documents);
        }
    }
    crate::ui::focus(tx, SURFACE);
    true
}

pub(super) fn key(s: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    let Some(folder) = active(s, tx.window_key()).and_then(|view| view.folder.as_ref()) else {
        return false;
    };
    let width = super::drawn_width(s, tx.window_key());
    if event.mods.cmd {
        let letter = match &event.key {
            Key::Text(letter) => letter.to_ascii_lowercase(),
            Key::Command(letter) => letter.to_ascii_lowercase().to_string(),
            _ => return false,
        };
        let action = super::rules::file_key(&letter, event.mods.alt, event.mods.shift);
        match action {
            Some(FileCommand::CopyPath) => {
                if !tx.key_repeat() {
                    copy_path(s, tx);
                }
            }
            Some(FileCommand::OpenIn) => {
                if !tx.key_repeat() {
                    draw::open_menu(s, tx.window_key());
                }
            }
            Some(FileCommand::OpenInDefaultApp) => {
                if !tx.key_repeat() {
                    open_outside(s, tx);
                }
            }
            _ => return false,
        }
        return true;
    }
    if event.mods != Mods::default() {
        return false;
    }
    if event.key == Key::Left {
        return !super::find::has_focus(tx)
            && !tx.focus_within("note-fields")
            && back(s, width, tx);
    }
    if folder.model.columns(width) == Columns::File || tx.focused() != Some(SURFACE) {
        return false;
    }
    match event.key {
        Key::Up | Key::Down if folder.model.listing().is_some() => {
            let folder = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog)
                .and_then(|view| view.folder.as_mut())
                .unwrap();
            if let Some(at) = folder.model.step(event.key == Key::Down) {
                draw::reveal(at, tx);
            }
            true
        }
        Key::Right | Key::Enter if folder.model.cursor().is_some() => {
            if !tx.key_repeat() {
                pick(s, folder.model.cursor().unwrap(), tx);
            }
            true
        }
        _ => false,
    }
}

fn copy_path(s: &mut App, tx: &mut Tx) {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return;
    }
    let Some(folder) = active_mut(&mut s.windows.get_mut(tx.window_key()).dialog)
        .and_then(|view| view.folder.as_mut())
    else {
        return;
    };
    folder.copied = true;
    let path = folder.model.path().to_owned();
    outside::copy_text(s, path, tx);
}

fn open_outside(s: &mut App, tx: &mut Tx) {
    let Some(path) = active(s, tx.window_key())
        .and_then(|view| view.folder.as_ref())
        .map(|folder| folder.model.path().to_owned())
    else {
        return;
    };
    outside::folder(s, path, tx);
}
