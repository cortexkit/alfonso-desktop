//! A clipboard-only picture has no path until the cache write succeeds.
//! The window that received the paste owns the insertion, not whichever
//! window happens to draw the shared draft first.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

use rune::{ClipboardImage, Tx};

use super::{App, editor, insert_paths, keep_draft, paste_field, writable};

pub(super) const SAVING: &str = "Wait for the picture to finish saving.";
const FAILED: &str = "Couldn’t save the picture. Nothing was pasted.";
const CHANGED: &str = "The message changed. Paste the picture again.";

pub(in crate::panes::room_posts) struct Pending {
    room: String,
    pane: u64,
    before: Option<usize>,
    revision: u64,
    selection: (usize, usize),
    saved: Receiver<Option<PathBuf>>,
}

pub(super) fn saving(s: &App, room: &str) -> bool {
    s.windows.iter().any(|window| {
        window
            .panes
            .room_posts
            .paste
            .as_ref()
            .is_some_and(|paste| paste.room == room)
    })
}

pub(super) fn start(
    s: &mut App,
    pane: u64,
    room: &str,
    before: Option<usize>,
    image: ClipboardImage,
    tx: &mut Tx,
) {
    let window = s.windows.id_of(tx.window_key());
    let own = s.windows.get(window);
    if own.gate.looks_only() || !writable(s, window, pane).is_some_and(|shown| shown.id == room) {
        return;
    }
    if own.panes.room_posts.paste.is_some() || saving(s, room) {
        crate::pages::notify(s, SAVING.into(), tx);
        return;
    }
    #[cfg(test)]
    let cache = own.panes.room_posts.paste_cache.clone();
    #[cfg(not(test))]
    let cache = crate::panes::document::outside::file_cache();
    let Some(edit) = paste_field(editor(s, window, room), before) else {
        return;
    };
    let selection = (edit.anchor, edit.focus);
    // The paste changes what the person means to send before it changes
    // the words. Retire a pending confirmation in any window now, even if
    // the save fails. `touch` keeps each editor's selection and undo.
    let shared = s.panes.room_posts.drafts.by_room.get_mut(room).unwrap();
    shared.touch();
    let revision = shared.revision();
    super::follow(s, room);
    let Some(cache) = cache.filter(|path| path.is_absolute() && path.to_str().is_some()) else {
        crate::pages::notify(s, FAILED.into(), tx);
        return;
    };
    let wake = s.live.as_ref().map(|live| live.poll_waker());
    let (send, saved) = mpsc::channel();
    // Hashing, writing and flushing even one large screenshot can take
    // several frames. No file path goes in the draft before all three finish.
    let task = std::thread::Builder::new().spawn(move || {
        let name = alfonso_core::panes::chat_files::pasted_name("png");
        let copy =
            alfonso_core::panes::document::cache_copy(&cache, &name, "image/png", image.png());
        if send.send(copy.ok()).is_ok()
            && let Some(wake) = wake
        {
            wake();
        }
    });
    if task.is_err() {
        crate::pages::notify(s, FAILED.into(), tx);
        return;
    }
    s.windows.get_mut(window).panes.room_posts.paste = Some(Box::new(Pending {
        room: room.to_owned(),
        pane,
        before,
        revision,
        selection,
        saved,
    }));
}

pub(in crate::panes::room_posts) fn poll(s: &mut App, shown: &[u64], tx: &mut Tx) -> bool {
    let window = s.windows.id_of(tx.window_key());
    let own = s.windows.get(window);
    let Some(paste) = own.panes.room_posts.paste.as_ref() else {
        return false;
    };
    let path = match paste.saved.try_recv() {
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => None,
        Ok(path) => path,
    };
    let paste = s
        .windows
        .get_mut(window)
        .panes
        .room_posts
        .paste
        .take()
        .unwrap();
    let room = &paste.room;
    if s.windows.get(window).gate.looks_only()
        || !shown.contains(&paste.pane)
        || !writable(s, window, paste.pane).is_some_and(|shown| &shown.id == room)
    {
        return true;
    }
    let Some(path) = path else {
        crate::pages::notify(s, FAILED.into(), tx);
        return true;
    };
    // `before` is a quote index, not an identity. The draft revision
    // changes even if a different quote takes that index during the save.
    if s.panes
        .room_posts
        .drafts
        .by_room
        .get(room)
        .is_some_and(|draft| draft.revision() == paste.revision)
        && let Some(edit) = paste_field(editor(s, window, room), paste.before)
        && (edit.anchor, edit.focus) == paste.selection
    {
        insert_paths(edit, &[path]);
        keep_draft(s, window, room);
        if let Some(editor) = s.windows.get(window).boxes.room(room) {
            editor.require_draw();
        }
        crate::composer_mentions::blurred(
            s,
            window,
            &crate::composer_mentions::BoxAt::Room {
                pane: paste.pane,
                room: room.clone(),
            },
        );
    } else {
        crate::pages::notify(s, CHANGED.into(), tx);
    }
    true
}
