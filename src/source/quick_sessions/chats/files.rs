//! Files in a quick session's message box. A quick session has no project
//! folder, so a file goes only into the message's prompt, uploaded by the
//! Send press that sends it ([`super::send`]); attaching one writes nothing.
//! Adding or taking out a file is an edit of the message: the box's
//! revision goes up, so no press reviewed before sends it, and words a
//! message may have arrived with can be sent again once their files change.

use std::path::PathBuf;

use alfonso_core::attachments::{Staged, occipital_bounds, stage_with_bounds};
use alfonso_core::panes::chat_files::{is_picture, read_path};
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::upload::sha256;
use rune::Tx;

use crate::state::{App, Which};

/// Whether window `which`'s box over `chat` takes files now: its row is
/// proved, its computer can be reached and its details give files a limit
/// above none.
pub(crate) fn offered(s: &App, which: impl Which, chat: &QuickChatKey) -> bool {
    super::authority(s, which, chat).is_some()
        && !super::away(s, chat)
        && s.data
            .quick_sessions
            .chats
            .details(chat)
            .is_some_and(super::details::Details::takes_files)
}

/// Opens the system's file picker for window `tx`'s box over `chat`. A
/// window a script drives opens none.
pub(crate) fn pick(s: &mut App, chat: &QuickChatKey, tx: &mut Tx) {
    if !offered(s, tx.window_key(), chat) {
        return;
    }
    let window = s.windows.id_of(tx.window_key());
    let chat = chat.clone();
    let number = s.windows.number(window);
    let unavailable = crate::chat::files::PICK_UNAVAILABLE;
    if !s.windows.get(window).gate.looks_only()
        && s.data
            .quick_sessions
            .chats
            .draft(number, &chat)
            .is_some_and(|draft| draft.note.as_deref() == Some(unavailable))
    {
        s.data.quick_sessions.chats.draft_mut(number, &chat).note = None;
        crate::source::quick_sessions::look::refresh_window(s, window);
    }
    crate::chat::files::pick_files(s, tx, "Attach", move |s, answer, _| match answer {
        Ok(Some(paths)) => add(s, window, &chat, &paths),
        Ok(None) => {}
        Err(_) => {
            if !s.windows.has(window) || !offered(s, window, &chat) {
                return;
            }
            let number = s.windows.number(window);
            s.data.quick_sessions.chats.draft_mut(number, &chat).note =
                Some(crate::chat::files::PICK_UNAVAILABLE.into());
            crate::source::quick_sessions::look::refresh_window(s, window);
        }
    });
}

/// Adds the files at `paths` to window `which`'s box over `chat`, in order,
/// within the limits the chat's details give. One that can't be read or is
/// too large is left out, and the box says why.
pub(crate) fn add(s: &mut App, which: impl Which, chat: &QuickChatKey, paths: &[PathBuf]) {
    let chats = &s.data.quick_sessions.chats;
    // A file picked before the session was deleted goes nowhere now, and
    // must not clear what the box says of its last message.
    if !chats.sendable(chat) {
        return;
    }
    let limits = chats.details(chat).and_then(|details| details.attachments);
    let bounds = occipital_bounds(limits);
    let mut staged = Vec::new();
    let mut left_out = None;
    for path in paths {
        match read_path(path.clone(), bounds) {
            None => {}
            Some(Err((reason, _))) => left_out = Some(reason),
            Some(Ok((name, bytes, _))) => match stage_with_bounds(&name, bytes, bounds) {
                Ok(file) => staged.push(file),
                Err(reason) => left_out = Some(reason),
            },
        }
    }
    if staged.is_empty() && left_out.is_none() {
        return;
    }
    put(s, which, chat, staged, left_out);
}

/// Adds the picture `bytes`, pasted from the clipboard, as [`add`] adds one
/// from a file, under the name `name`.
pub(crate) fn add_picture(
    s: &mut App,
    which: impl Which,
    chat: &QuickChatKey,
    name: &str,
    bytes: Vec<u8>,
) {
    let chats = &s.data.quick_sessions.chats;
    let limits = chats.details(chat).and_then(|details| details.attachments);
    let (staged, left_out) = match stage_with_bounds(name, bytes, occipital_bounds(limits)) {
        Ok(file) => (vec![file], None),
        Err(reason) => (Vec::new(), Some(reason)),
    };
    put(s, which, chat, staged, left_out);
}

fn put(
    s: &mut App,
    which: impl Which,
    chat: &QuickChatKey,
    staged: Vec<Staged>,
    left_out: Option<String>,
) {
    for file in staged.iter().filter(|file| is_picture(&file.mime)) {
        // The box shows a small copy, made away from the window's thread.
        s.chat_files
            .reader_picture(&sha256(&file.bytes), &file.bytes);
    }
    let window = s.windows.number(which);
    let chats = &mut s.data.quick_sessions.chats;
    chats.edited(window, chat);
    let draft = chats.draft_mut(window, chat);
    draft.files.extend(staged);
    draft.note = left_out;
    crate::source::quick_sessions::look::refresh_window(s, which);
}

/// Takes the file at `index` out of window `which`'s box over `chat`.
pub(crate) fn remove(s: &mut App, which: impl Which, chat: &QuickChatKey, index: usize) {
    let window = s.windows.number(which);
    let chats = &mut s.data.quick_sessions.chats;
    let draft = chats.draft_mut(window, chat);
    if index >= draft.files.len() {
        return;
    }
    draft.files.remove(index);
    draft.note = None;
    chats.edited(window, chat);
    crate::source::quick_sessions::look::refresh_window(s, which);
}
