//! The clarification conversation inside the ask's scrolling column.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::model::Ask;
use alfonso_core::panes::ask_dialog as rules;
use rune::{El, GrowthSpec, Tx, col, el};

use super::{Dialog, Opened, ThreadPosition, parts, thread_column, thread_photos};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::scale::S8;

// Room for the heading, a few lines of text and the time. Rune measures the
// actual height as the entry approaches the viewport.
const ROW_GUESS: f32 = 108.;

fn list_key(ask: &str) -> String {
    format!("ask-replies-{ask}")
}

pub(super) fn entry_target(ask: &str, at: usize) -> String {
    format!("{}/{}", list_key(ask), parts::entry_key(at))
}

/// The ask dialog that draws ask `id` in the window `which`. The window
/// also draws the dialogs that a dialog opened over them covers
/// (`dialog::stack`), so this is the covered dialog showing that ask when
/// there is one, or else the open dialog when it is an ask. The covered
/// dialogs are looked through first: a covered ask then reads nothing of
/// the open dialog, so a change in the dialog over it builds none of its
/// rows again.
pub(super) fn drawn<'a>(s: &'a App, which: impl Which, id: &str) -> Option<&'a Opened> {
    let window = s.windows.get(which);
    window
        .covered_dialogs
        .iter()
        .find_map(|(dialog, _)| match dialog {
            Dialog::Ask(opened) if opened.id == id => Some(&**opened),
            _ => None,
        })
        .or_else(|| match &*window.dialog {
            Some(Dialog::Ask(opened)) => Some(&**opened),
            _ => None,
        })
}

/// The thread's entries, oldest first, with the outgoing question after
/// them until the thread holds it. The ticks on the person's own
/// entries say how far each has gone, so no line under the thread says that
/// a reply is awaited. Rune builds the rows in sight later, handing each the
/// app, so the rows keep the id of the window that draws the list.
pub(super) fn list(
    window: WindowId,
    ask: &Ask,
    opened: &Opened,
    closed: bool,
    width: f32,
    layout: usize,
) -> El {
    let entries = ask.thread.len() + usize::from(opened.pending.is_some());
    let id = ask.id.clone();
    let first = opened.thread_first[layout].clone();
    col()
        .key(list_key(&ask.id))
        .w_full()
        .gap(S8)
        .growth(GrowthSpec::default())
        .virtual_rows(
            entries,
            ROW_GUESS,
            move |_: &App, at| parts::entry_key(at).into(),
            move |s: &App, at| entry(&InWindow::new(s, window), &id, at, width, closed),
        )
        .virtual_rows_version(entries)
        .virtual_overscan(0.5, 0.25)
        .on_visible_rows(move |_: &mut App, range| {
            first.set((!range.is_empty()).then_some(range.start));
            false
        })
}

/// A reader replaces the thread's viewport, so Rune loses its measured row
/// heights. Keep the entry under the viewport edge, not its estimated offset.
pub(super) fn remember(s: &App, tx: &mut Tx) {
    let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog else {
        return;
    };
    let two = rules::two_columns(super::drawn_width(s, tx.window_key()));
    let layout = usize::from(two);
    let position = &opened.thread_scroll[layout];
    let Some(at) = opened.thread_first[layout].get().filter(|_| {
        opened.document.is_none() && matches!(position.get(), Some(ThreadPosition::Offset(_)))
    }) else {
        return;
    };
    let tops = Rc::new(Cell::new([None, None]));
    for (index, key) in [thread_column(two).into(), entry_target(&opened.id, at)]
        .into_iter()
        .enumerate()
    {
        let tops = tops.clone();
        let position = position.clone();
        // The layout reads run before the commit that removes the thread.
        tx.read_layout(key, move |s: &mut App, rect, tx| {
            if let Some(Dialog::Ask(opened)) = &*s.windows.get(tx.window_key()).dialog
                && opened.document.is_none()
                && Rc::ptr_eq(&position, &opened.thread_scroll[layout])
            {
                return;
            }
            let mut y = tops.get();
            y[index] = rect.map(|r| r[1]);
            tops.set(y);
            if let [Some(top), Some(row)] = y {
                position.set(Some(ThreadPosition::Entry {
                    at,
                    inset: row - top,
                }));
            }
        });
    }
}

fn entry(s: &InWindow, id: &str, at: usize, width: f32, closed: bool) -> El {
    let window = s.id();
    let Some(opened) = drawn(s, window, id) else {
        return el();
    };
    if opened.id != id {
        return el();
    }
    let kept = entry_target(id, at);
    #[cfg(test)]
    let depth = crate::screen_tests::kept_rows::List::read_depth();
    rune::memo::region_with(
        kept.clone(),
        (width.to_bits(), closed, Rc::as_ptr(&opened.opening)),
        || {
            // Replies and their attachment images can arrive separately.
            // Reading the dialog that holds the ask again here makes a
            // change to it build the row again.
            let model = &*s.model;
            let _ = drawn(s, window, id);
            let _ = &*s.data.closed_ask;
            let ask = opened.held.borrow();
            #[cfg(test)]
            {
                use crate::screen_tests::kept_rows::List;
                if List::read_depth() > depth {
                    List::AskReplies.built();
                    BUILDS.with(|builds| {
                        if let Some(active) = &mut *builds.borrow_mut() {
                            active.push(at);
                        }
                    });
                }
            }
            let name = rules::asker_name(&ask, model.agent(&ask.agent));
            let (line, photos) = if let Some(entry) = ask.thread.get(at) {
                let mut line =
                    rules::thread_line(&ask, at, &name, closed, opened.seen, model.now, s.zone());
                // The person had read what stood above their question.
                line.new &= opened
                    .pending
                    .as_ref()
                    .is_none_or(|(_, length, _)| at >= *length);
                (
                    line,
                    (!entry.attachments.is_empty()).then(|| {
                        thread_photos::stored_row(
                            s,
                            &ask,
                            &entry.attachments,
                            &at.to_string(),
                            width,
                        )
                    }),
                )
            } else if let Some((words, _, sent)) = &opened.pending {
                let waits = s.panes.ask_dialog.sent_questions.contains_key(id);
                let pending_line = if opened.exchange.sending && opened.exchange.sending_question {
                    rules::sending_line
                } else if waits {
                    rules::unsent_line
                } else {
                    rules::recorded_line
                };
                (
                    pending_line(words, *sent, &name, model.now, s.zone()),
                    thread_photos::pending_row(s, opened, width),
                )
            } else {
                return el().key(kept.clone());
            };
            let unsent = (at >= ask.thread.len())
                .then(|| super::unsent::line(s, opened))
                .flatten();
            parts::bubble(s, at, &line, width, photos)
                .children(unsent)
                .key(kept.clone())
        },
    )
}

#[cfg(test)]
thread_local! {
    static BUILDS: std::cell::RefCell<Option<Vec<usize>>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
pub(super) fn record_builds(run: impl FnOnce()) -> Vec<usize> {
    BUILDS.with(|builds| {
        *builds.borrow_mut() = Some(Vec::new());
        run();
        builds.take().unwrap_or_default()
    })
}
