//! Each window has its own draft. A row on another computer can have the
//! very same session and program names, so its files must not match here.

use super::{App, Outcome, QuickChatKey, QuickDraft, Shown, Which};
use crate::drafts::DraftsFile;

pub(super) fn prefix(chat: &QuickChatKey) -> String {
    let parts = [
        chat.computer(),
        chat.runner(),
        chat.harness(),
        chat.session(),
    ];
    format!(
        "quick/{}/",
        serde_json::to_string(&parts).expect("four strings")
    )
}

fn key(chat: &QuickChatKey, window: u64, uncertain: bool) -> String {
    let state = if uncertain { "unconfirmed" } else { "draft" };
    format!("{}{window}/{state}", prefix(chat))
}

fn clear(file: &mut DraftsFile, key: &str) {
    file.set(key, Default::default());
    file.set_files(key, Vec::new());
}

pub(crate) fn forget_draft(s: &mut App, window: u64, chat: &QuickChatKey) {
    for uncertain in [false, true] {
        clear(Shown::quiet(&mut s.drafts), &key(chat, window, uncertain));
    }
}

/// A reopened window takes its own draft first. A window that no longer
/// exists cannot reclaim its box, so make that draft available on the next
/// visit instead. Never move a draft out of another open window.
pub(crate) fn restore_draft(s: &mut App, which: impl Which, chat: &QuickChatKey) {
    let window = s.windows.number(which);
    if s.windows.get(which).gate.looks_only()
        || s.data.quick_sessions.chats.draft(window, chat).is_some()
    {
        return;
    }
    let file = Shown::peek(&s.drafts);
    let prefix = prefix(chat);
    let candidate = file
        .held()
        .messages
        .keys()
        .chain(file.held().files.keys())
        .filter_map(|id| {
            let (number, state) = id.strip_prefix(&prefix)?.split_once('/')?;
            let number = number.parse::<u64>().ok()?;
            let uncertain = match state {
                "draft" => false,
                "unconfirmed" => true,
                _ => return None,
            };
            if number != window && s.windows.numbered().any(|(n, _)| n == number) {
                return None;
            }
            Some((number, uncertain, id))
        })
        .min_by_key(|(n, uncertain, _)| (*n != window, *n, !*uncertain));
    let Some((number, uncertain, id)) = candidate else {
        return;
    };
    let mut draft = QuickDraft {
        words: file
            .get(id)
            .map(crate::quote_box::Draft::from_saved)
            .unwrap_or_default(),
        possibly_received: uncertain,
        outcome: uncertain.then_some(Outcome::PossiblyReceived),
        saved: (number == window).then_some((0, uncertain)),
        ..Default::default()
    };
    let files = draft.files.take_kept(file.files(id));
    s.chat_files.show_kept(id, files);
    s.data
        .quick_sessions
        .chats
        .drafts
        .insert((window, chat.clone()), draft);
    if number != window {
        forget_draft(s, number, chat);
        keep_drafts(s);
    }
}

/// Copy only changes. In particular a long draft and its quotes aren't
/// cloned on each frame while another chat streams. A press that may have
/// reached the service stays blocked after a restart until the person edits.
pub(crate) fn keep_drafts(s: &mut App) {
    let chats = &mut s.data.quick_sessions.chats;
    for ((window, chat), draft) in &mut chats.drafts {
        let uncertain = draft.possibly_received
            || chats.pending.iter().any(|pending| {
                pending.captured
                    && !pending.not_sent
                    && pending.from.window == *window
                    && pending.from.chat == *chat
                    && pending.from.revision == draft.revision
            });
        let current = (draft.revision, uncertain);
        if draft.saved == Some(current) {
            continue;
        }
        let file = Shown::quiet(&mut s.drafts);
        if let Some((_, previous)) = draft.saved
            && previous != uncertain
        {
            clear(file, &key(chat, *window, previous));
        }
        let id = key(chat, *window, uncertain);
        file.set(&id, draft.words.saved());
        file.set_files(&id, draft.files.kept());
        draft.saved = Some(current);
    }
}
