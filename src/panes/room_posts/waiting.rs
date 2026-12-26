//! The person's posts that didn't go straight through. Each stays among the
//! room's posts until the module takes it, and the drafts file keeps it so a
//! restart loses none. A post the module couldn't take for now, or whose
//! answer was lost, goes again by itself under its first request, whose
//! sendId lets the module take it at most once; the mark where its time
//! goes says how it stands and offers what the person can do with it
//! (`posting::post_mark`).

use alfonso_core::menus::Row;
use alfonso_core::panes::room::posting::{self, Mark, MarkPress, PostAction};
use alfonso_core::panes::room::shared::edit_text;
use alfonso_core::wire::unsent;
use rune::{PointerPress, TextEdit, Tx, WakeKey};

use crate::menu::{Item, Opened};
use crate::shared_clock;
use crate::shown::Shown;
use crate::state::App;

/// What the menu of a post that didn't go straight through is called.
const MENU: &str = "Post commands";

/// Each window's one wake for the next waiting post's try or mark. Any
/// number no other wake in the window uses.
const WAKE: WakeKey = WakeKey::new(0x524f_4f4d_5741_4954);

/// The key of post `id`'s mark.
pub(super) fn mark_key(id: &str) -> String {
    format!("room-mark-{id}")
}

/// Takes back, at the app's start, the posts the drafts file kept because
/// the module hadn't taken them yet.
pub(crate) fn restore(data: &mut crate::source::Data, drafts: &crate::drafts::DraftsFile) {
    let writes = Shown::quiet(&mut data.room_writes);
    for (room, posts) in drafts.posts() {
        writes.restore(room, posts, unsent::CLOSED_WHILE_SENDING);
    }
}

/// Makes the drafts file hold every room's posts the module hasn't taken
/// yet, as they stand now; the file saves a change at once.
pub(crate) fn keep(s: &mut App) {
    let saved = Shown::peek(&s.data.room_writes).saved_posts();
    let drafts = Shown::quiet(&mut s.drafts);
    let gone: Vec<String> = drafts
        .posts()
        .keys()
        .filter(|room| !saved.contains_key(*room))
        .cloned()
        .collect();
    for room in gone {
        drafts.set_posts(&room, Vec::new());
    }
    for (room, posts) in saved {
        drafts.set_posts(&room, posts);
    }
}

/// At each frame of a window no script drives: sends each waiting post
/// whose wait is over again, under its first request, shows the mark of
/// each that has waited long enough, keeps the drafts file in step and
/// wakes the window for the next. A window a script drives sends and saves
/// nothing. Returns whether a mark began to show or a post went again.
pub(crate) fn poll(s: &mut App, tx: &mut Tx) -> bool {
    if s.windows.get(tx.window_key()).gate.looks_only() {
        return false;
    }
    let now = shared_clock::now(s, tx);
    let mut changed = false;
    // Again until nothing is due: a try that failed at once, with no link to
    // send it on, starts its next wait from now.
    let next = loop {
        let retries = Shown::quiet(&mut s.data.room_writes).due_retries(now.seconds());
        changed |= retries.marked || !retries.due.is_empty();
        if retries.due.is_empty() {
            break retries.next;
        }
        // Each post due is on its way again, and so no longer the person's
        // to send by hand: a computer check waiting to send one of them
        // again ends here, even if the post comes back to wait before the
        // check's window looks again.
        s.screen_reader
            .arrived(&s.data, crate::shown::ShownBy::peek(&s.model));
        for (id, op, params) in retries.due {
            s.room_dispatch(id, op, params);
        }
    };
    if changed {
        // The marks are drawn from the kept requests.
        Shown::apply(&mut s.data.room_writes, |_| true);
        *s.data.room_rows_version += 1;
    }
    keep(s);
    tx.wake_at_key(WAKE, now.wake(next.unwrap_or(f64::INFINITY)));
    changed
}

/// Sends every waiting post at the next frame: the link to the module came
/// back, or the person came back to a window.
pub(crate) fn try_waiting_now(data: &mut crate::source::Data) {
    Shown::quiet(&mut data.room_writes).retry_waiting_now();
}

fn kept<'a>(
    s: &'a App,
    room: &str,
    id: &str,
) -> Option<&'a alfonso_core::wire::rooms::PendingSend> {
    s.data
        .room_writes
        .pending(room)
        .iter()
        .find(|pending| pending.id == id)
}

/// Post `id`'s mark and words, while it has a mark.
fn marked(s: &App, room: &str, id: &str) -> Option<(Mark, String)> {
    let pending = kept(s, room, id)?;
    let mark = posting::post_mark(pending)?;
    let text = pending.params["text"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    Some((mark, text))
}

/// A press on post `id`'s mark, keyed `control`: a waiting post goes now,
/// under its first request ([`super::send::retry`]); any other opens the
/// post's menu under the mark.
pub(super) fn press(s: &mut App, pane: u64, room: &str, id: &str, control: &str, tx: &mut Tx) {
    let Some((mark, text)) = marked(s, room, id) else {
        return;
    };
    match mark.press {
        MarkPress::TryNow => {
            let window = s.windows.id_of(tx.window_key());
            let again = super::send::Again::Mark;
            if let Some(offer) = super::send::Retry::of(s, window, pane, room, id, again) {
                super::send::retry(s, tx, control, offer);
            }
        }
        MarkPress::Menu => {
            let items = mark
                .menu
                .iter()
                .map(|&action| item(pane, room, id, &text, action))
                .collect();
            Opened::new(control.to_string(), MENU, items)
                .highlight_first()
                .show(s, tx);
        }
    }
}

/// The menu of post `id` at the pointer, while the post has a mark.
/// Returns whether it opened.
pub(super) fn menu_at(
    s: &mut App,
    pane: u64,
    room: &str,
    id: &str,
    point: PointerPress,
    tx: &mut Tx,
) -> bool {
    let Some((mark, text)) = marked(s, room, id) else {
        return false;
    };
    let rows = mark.menu.into_iter().map(Row::Command);
    Opened::show_at(s, tx, point, MENU, rows, |action| {
        item(pane, room, id, &text, action)
    });
    true
}

fn item(pane: u64, room: &str, id: &str, text: &str, action: PostAction) -> Item {
    let label = action.label();
    let (room, id) = (room.to_string(), id.to_string());
    match action {
        PostAction::CopyText => Item::copy(label, text.to_string()),
        PostAction::Delete => Item::action(label, move |s, _| super::send::discard(s, &room, &id)),
        PostAction::Edit => {
            let words = text.to_string();
            Item::action(label, move |s, tx| edit(s, pane, &room, &id, &words, tx))
        }
    }
}

/// Puts a refused post's words back in the room's message box, after what
/// it holds, and takes the post off the list. Nothing is sent.
fn edit(s: &mut App, pane: u64, room: &str, id: &str, words: &str, tx: &mut Tx) {
    super::send::restore_draft(s, room);
    let which = tx.window_key();
    let field = &mut super::send::editor(s, which, room).after;
    let text = edit_text(&field.text, words);
    *field = TextEdit::new("");
    field.insert(&text);
    super::send::keep_draft(s, which, room);
    super::send::discard(s, room, id);
    crate::ui::focus(tx, super::words_key(pane, room));
}
