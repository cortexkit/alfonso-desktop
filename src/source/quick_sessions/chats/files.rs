//! Files in a quick session's message box. A quick session has no project
//! folder, so a file goes only into the message's prompt, uploaded by the
//! Send press that sends it ([`super::send`]); attaching one writes nothing.
//! They are read and prepared as a Fonso's are ([`crate::chat::files`]). A file
//! that joins the message or leaves it is an edit of it: the box's revision goes
//! up, so no press reviewed before sends it, and words a message may have
//! arrived with can be sent again once their files change.

use alfonso_core::wire::quick_chat::QuickChatKey;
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
            .is_some_and(|draft| draft.files.note.as_deref() == Some(unavailable))
    {
        s.data
            .quick_sessions
            .chats
            .draft_mut(number, &chat)
            .files
            .note = None;
        crate::source::quick_sessions::look::refresh_window(s, window);
    }
    crate::chat::files::pick_files(s, tx, "Attach", move |s, answer, _| match answer {
        Ok(Some(paths)) => crate::chat::files::add_quick(s, window, &chat, &paths),
        Ok(None) => {}
        Err(_) => {
            if !s.windows.has(window) || !offered(s, window, &chat) {
                return;
            }
            let number = s.windows.number(window);
            s.data
                .quick_sessions
                .chats
                .draft_mut(number, &chat)
                .files
                .note = Some(crate::chat::files::PICK_UNAVAILABLE.into());
            crate::source::quick_sessions::look::refresh_window(s, window);
        }
    });
}
