//! The query a resumed web search names, on its chat row and on the head of
//! a call dialog open on it, from what the app already holds of that exact
//! call: the open call dialogs' reads and the call reader's cache. Nothing
//! here reads anything; the dialog open on the call reads its records
//! ([`alfonso_core::panes::call_dialog::page::reads_stored_query`]).
//!
//! A search's input names no query once it is resumed, so its row and head
//! say "Web search" ([`crate::chat::tools::WEB_SEARCH`]) until a record of
//! it is held. The words then come from the shared chat library through
//! [`resumed::stored_query`]: a final record from any holder stands over a
//! start record from any, and a final record with no query says "Web
//! search" again. A record is taken only for the chat, call key and view
//! pin the row names; any other is no record of it.
//!
//! The titles are worked out again only when what they come from may have
//! changed: the chat's rows (a new projection), the cache's revision, or an
//! open dialog's draw version on that chat. A chat with no resumed search
//! costs a pointer comparison.

use std::collections::BTreeMap;
use std::sync::{Arc, Weak};

use alfonso_core::panes::call_dialog::cache::Cache;
use alfonso_core::panes::call_view::resumed;
use alfonso_core::wire::tool_display::{self, ToolDisplay};
use alfonso_core::wire::transcript::Key;
use serde_json::Value;

use super::running::newest_view;
use crate::chat::items::{Entry, Item, Resumed};
use crate::chat::pane::Titles;
use crate::chat::subject::Subject;
use crate::chat::tools::WEB_SEARCH;
use crate::dialog::Dialog;
use crate::shown::{Shown, ShownBy};
use crate::state::App;

/// What one open call dialog read for the call its opening reads: the
/// chat, the call, and the dialog's display.
pub(crate) type Reading<'a> = (&'a Key, &'a tool_display::Call, &'a ToolDisplay);

/// What a chat's resumed search titles, or a dialog's head, were last worked
/// out from: the cache's revision, and each open call dialog on the chat as
/// its window's cell id and draw version.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    cache: u64,
    dialogs: Vec<(u64, u64)>,
}

impl Stamp {
    /// Whether this stamp still holds, compared without allocating.
    fn holds(&self, cache: u64, dialogs: impl Iterator<Item = (u64, u64)>) -> bool {
        self.cache == cache && self.dialogs.iter().copied().eq(dialogs)
    }
}

/// The resumed web searches among a chat's rows, and what their titles were
/// last worked out from.
#[derive(Default)]
pub(crate) struct Searches {
    /// The items the searches were found in. Holding it keeps the items'
    /// address from being reused, so a new projection is always told apart.
    from: Weak<Vec<Item>>,
    /// Each resumed search row in those items: its row id, and where its
    /// record is looked up.
    calls: Vec<(String, Arc<Resumed>)>,
    stamp: Option<Stamp>,
}

impl Searches {
    fn found_in(&self, items: &Arc<Vec<Item>>) -> bool {
        std::ptr::eq(self.from.as_ptr(), Arc::as_ptr(items))
    }
}

/// The resumed web search rows among `items`.
fn resumed_rows(items: &[Item]) -> Vec<(String, Arc<Resumed>)> {
    let mut found = Vec::new();
    for item in items {
        let Item::Work { entries, .. } = item else {
            continue;
        };
        for entry in entries {
            if let Entry::Call(call) = entry
                && let Some(resumed) = &call.resumed
            {
                found.push((call.id.clone(), resumed.clone()));
            }
        }
    }
    found
}

/// The query resumed search `call` names, from the cache and the dialogs'
/// `readings`. Only a dialog whose opening reads exactly this call, in this
/// chat and under this pin, is asked; of those, the one whose record was
/// read under the newest view stands. `None` while no held record names a
/// query.
pub(crate) fn stored_query<'a, I>(
    call: &Resumed,
    cache: &'a Cache,
    readings: impl Fn() -> I,
) -> Option<String>
where
    I: Iterator<Item = Reading<'a>>,
{
    let (chat, key, pin) = (&call.chat, call.call.as_str(), call.pin.as_str());
    let displays = || {
        readings()
            .filter(move |(on, opened, _)| *on == chat && opened.key == key && opened.pin == pin)
            .map(|(_, _, display)| display)
    };
    let (_, summary) = newest_view(chat, cache, pin, displays())?;
    let newest = |field: &dyn Fn(&'a ToolDisplay) -> Option<&'a Value>| {
        displays()
            .filter_map(|display| {
                Some((
                    display.record_view_revision(chat, key, pin),
                    field(display)?,
                ))
            })
            .max_by_key(|(revision, _)| *revision)
            .map(|(_, value)| value)
    };
    let held = newest(&|display| display.record(chat, key)?.record.as_ref());
    let kept = held
        .is_none()
        .then(|| cache.kept_record(chat, key, pin))
        .flatten();
    let record = held.or(kept.as_ref());
    let start = match record {
        Some(_) => None,
        None => newest(&|display| display.kept_start(chat, key)),
    };
    resumed::stored_query(summary, record, start)
}

/// The dialogs open on any chat, each as its window's cell id and draw
/// version with what its opening reads, for those whose opening has begun.
fn readings(s: &App) -> impl Iterator<Item = (u64, u64, Reading<'_>)> {
    s.windows.iter().filter_map(|window| {
        let Some(Dialog::Call(opened)) = Shown::peek(&window.dialog) else {
            return None;
        };
        let opening = opened.reads.opening.as_ref()?;
        Some((
            Shown::id(&window.dialog),
            Shown::version(&window.dialog),
            (opening.chat(), opening.call(), &opened.reads.display),
        ))
    })
}

/// The dialogs among `readings` open on `chat`, as their cells and versions.
fn on_chat<'a>(
    readings: impl Iterator<Item = (u64, u64, Reading<'a>)>,
    chat: &'a Key,
) -> impl Iterator<Item = (u64, u64)> {
    readings.filter_map(move |(id, version, (on, _, _))| (on == chat).then_some((id, version)))
}

/// Names each resumed web search's stored query on the rows of the chats
/// in `shown`, made just before, and on the head of each call dialog open on
/// one. Returns whether anything shown changed.
pub(crate) fn search_titles(s: &mut App, shown: &[(Subject, Key)]) -> bool {
    // The heads first: a head written moves its dialog's version, which the
    // rows' stamps then already hold.
    let mut changed = dialog_heads(s);
    for (subject, chat) in shown {
        changed |= chat_rows(s, subject.key(), chat);
    }
    changed
}

/// The head of each call dialog open on a resumed search.
fn dialog_heads(s: &mut App) -> bool {
    let mut due = Vec::new();
    {
        let cache = &s.data.call_cache;
        let all = || readings(s);
        let read = || all().map(|(_, _, reading)| reading);
        for (cell, _, (chat, call, _)) in all() {
            if !resumed::pinned(call) {
                continue;
            }
            let Some(opened) =
                s.windows
                    .iter()
                    .find_map(|window| match Shown::peek(&window.dialog) {
                        Some(Dialog::Call(opened)) if Shown::id(&window.dialog) == cell => {
                            Some(opened)
                        }
                        _ => None,
                    })
            else {
                continue;
            };
            if opened
                .titled
                .as_ref()
                .is_some_and(|stamp| stamp.holds(cache.revision(), on_chat(all(), chat)))
            {
                continue;
            }
            let place = Resumed {
                chat: chat.clone(),
                call: call.key.clone(),
                pin: call.pin.clone(),
            };
            let title = stored_query(&place, cache, read).unwrap_or_else(|| WEB_SEARCH.to_owned());
            let stamp = Stamp {
                cache: cache.revision(),
                dialogs: on_chat(all(), chat).collect(),
            };
            due.push((cell, title, stamp));
        }
    }
    let mut changed = false;
    for window in s.windows.iter_mut() {
        let cell = Shown::id(&window.dialog);
        let Some(at) = due.iter().position(|(due, _, _)| *due == cell) else {
            continue;
        };
        let (_, title, stamp) = due.swap_remove(at);
        let differs = matches!(
            Shown::peek(&window.dialog),
            Some(Dialog::Call(opened)) if opened.heading_title() != title
        );
        if differs {
            changed = true;
            Shown::apply(&mut window.dialog, |dialog| {
                if let Some(Dialog::Call(opened)) = dialog {
                    opened.set_heading_title(title);
                }
                true
            });
        }
        if let Some(Dialog::Call(opened)) = Shown::quiet(&mut window.dialog) {
            opened.titled = Some(stamp);
        }
    }
    changed
}

/// The titles of chat `subject`'s resumed search rows, read from `chat`.
fn chat_rows(s: &mut App, subject: &str, chat: &Key) -> bool {
    let Some(held) = ShownBy::peek(&s.chats).get(subject) else {
        return false;
    };
    let items = held.items();
    let fresh = !held.searches.found_in(items);
    if !fresh && held.searches.calls.is_empty() {
        return false;
    }
    let cache = &s.data.call_cache;
    let all = || readings(s);
    if !fresh
        && held
            .searches
            .stamp
            .as_ref()
            .is_some_and(|stamp| stamp.holds(cache.revision(), on_chat(all(), chat)))
    {
        return false;
    }
    let calls = if fresh {
        resumed_rows(items)
    } else {
        held.searches.calls.clone()
    };
    let from = Arc::downgrade(items);
    if calls.is_empty() && held.shows_titles(&BTreeMap::new()) {
        // A projection with no resumed search: nothing to look up again
        // until the next one.
        let held = ShownBy::quiet(&mut s.chats).get_mut(subject).unwrap();
        held.searches = Searches {
            from,
            calls,
            stamp: None,
        };
        return false;
    }
    let mut titles = Titles::new();
    for (row, call) in &calls {
        if call.chat != *chat {
            continue;
        }
        if let Some(query) = stored_query(call, cache, || all().map(|(_, _, reading)| reading)) {
            titles.insert(row.clone(), query);
        }
    }
    let stamp = Stamp {
        cache: cache.revision(),
        dialogs: on_chat(all(), chat).collect(),
    };
    let differs = !held.shows_titles(&titles);
    if differs {
        ShownBy::apply_key(&mut s.chats, subject, |store| {
            store.get_mut(subject).unwrap().set_titles(titles);
            true
        });
    }
    let held = ShownBy::quiet(&mut s.chats).get_mut(subject).unwrap();
    held.searches = Searches {
        from,
        calls,
        stamp: Some(stamp),
    };
    differs
}
