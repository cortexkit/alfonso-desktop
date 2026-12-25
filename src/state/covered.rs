//! A window's page while a quick session stands in its place.
//!
//! The session covers the page and changes nothing of it: its layout mode,
//! tabs, zoom and undo wait as they were, no key acts on it, and none of its
//! panes is in sight, so none of them starts a read ([`App::covered`]). Back
//! then shows the page as the person left it. Rune, the framework that draws
//! the window, forgets two things with a page it no longer draws: where each
//! chat was scrolled to and which pane had the keyboard. So the press that
//! opens the session notes them ([`App::cover_page`]) and the press that
//! leaves it puts them back ([`App::uncover`]).
//!
//! A chat pane the person had scrolled up keeps the messages it stood at,
//! with nothing followed or read for it: [`App::settle_covered`] notes its
//! chat, which is then neither cut nor forgotten until the page shows again.

use std::collections::{HashMap, HashSet};

use alfonso_core::wire::transcript::Key;
use rune::Tx;

use super::{App, Which, WindowId};
use crate::chat::chat_ref::ChatRef;
use crate::chat::subject::Subject;
use crate::source::quick_sessions::area::{self, visit::KeptRow};
use crate::views::Component;

/// What Rune drops of a page a quick session covers, for Back to put back.
#[derive(Default)]
pub(crate) struct Kept {
    /// The first row in sight of each Chat pane that was scrolled away from
    /// its chat's end, and how far its top stood below the viewport's.
    rows: HashMap<u64, (String, f32)>,
    /// The pane that had the keyboard, or last had it before the press that
    /// opened the session took it.
    pane: Option<u64>,
}

impl App {
    /// Whether a quick session stands in the page's place in the window
    /// `which`, so that none of the page's panes is in sight.
    pub(crate) fn covered(&self, which: impl Which) -> bool {
        crate::rail::quick_area::stands(self, which)
    }

    /// Opens a quick session with `open`, from a press in the window `tx`
    /// runs in. Where that covers the window's page, notes what Back needs to
    /// show the page as it is now. Returns what `open` said: whether it opened.
    pub(crate) fn cover_page(
        &mut self,
        tx: &mut Tx,
        open: impl FnOnce(&mut App, WindowId) -> bool,
    ) -> bool {
        let window = self.windows.id_of(tx.window_key());
        let covered = self.covered(window);
        self.note_quick_row(window, tx);
        if !open(self, window) {
            return false;
        }
        if covered {
            return true;
        }
        let own = self.windows.get(window);
        // Only a pane of the group the window counts as focused, so giving it
        // the keyboard again moves the window to no other group or Alfonso.
        let pane = own.focused_pane.or(own.left_pane).filter(|&pane| {
            let root = &own.view.root;
            root.find(pane).is_some()
                && root
                    .group_of(pane)
                    .is_none_or(|group| self.focused_group_of(window) == Some(group))
        });
        for (pane, agent, _) in self.shown_chat_panes(window) {
            let viewport = Subject::Alfonso(agent.to_owned()).viewport(pane);
            if !own.chat_ring_positions.at_end(&viewport).offered() {
                continue;
            }
            // The answer comes once this press is done, while the page is
            // still laid out as the person saw it.
            tx.read_anchor(format!("rows-{pane}"), move |s: &mut App, row, _| {
                if let Some(row) = row
                    && let Some(own) = s.windows.live_mut(window)
                    && let Some(kept) = &mut own.kept
                {
                    kept.rows.insert(pane, row);
                }
            });
        }
        let own = self.windows.get_mut(window);
        own.kept = Some(Kept {
            rows: HashMap::new(),
            pane,
        });
        // No pane of the covered page has the keyboard, also where the press
        // left it there: its keys and their hints are not the session's.
        if own.focused_pane.is_some() {
            *own.focused_pane = None;
        }
        true
    }

    /// Notes where the lists of the quick session the window `which` shows
    /// are scrolled to, its Chat's and its Step log's, before a press shows
    /// something else there, as [`Self::cover_page`] notes the page's chats.
    fn note_quick_row(&mut self, which: WindowId, tx: &mut Tx) {
        let Some(visit) = area::visit(self, which) else {
            return;
        };
        let (serial, chat) = (visit.serial(), &visit.shown.chat);
        let own = self.windows.get(which);
        for (pane, component) in visit.tree().panes() {
            let list = match component {
                Component::Chat => {
                    let viewport = Subject::quick(chat).viewport(pane);
                    let away = own.chat_ring_positions.at_end(&viewport).offered();
                    away.then(|| format!("rows-{pane}"))
                }
                Component::StepLog => own.panes.step_log.away_from_end(pane, chat),
                _ => None,
            };
            let Some(list) = list else {
                continue;
            };
            tx.read_anchor(list.clone(), move |s: &mut App, row, _| {
                if let Some((row, at)) = row {
                    area::keep_row(s, which, serial, pane, KeptRow { list, row, at });
                }
            });
        }
    }

    /// Once the window `tx` runs in shows again the page a quick session
    /// covered, puts each chat back at the row it stood at and, for `back`,
    /// gives the keyboard back to the pane that had it. A press that chose
    /// the page or an Alfonso moves the keyboard itself. Where Back shows an
    /// earlier session instead, its own chat and keyboard are put back.
    pub(crate) fn uncover(&mut self, back: bool, tx: &mut Tx) {
        let window = self.windows.id_of(tx.window_key());
        if self.covered(window) {
            if back && let Some(visit) = area::visit(self, window) {
                for KeptRow { list, row, at } in visit.kept_rows() {
                    tx.scroll_key_to(format!("{list}/{row}"), *at);
                }
                for (pane, component) in visit.tree().panes() {
                    if let Some(scroller) = crate::panes::scroller(pane, component)
                        && let Some(at) = visit.scroll_of(pane, component)
                        && at.get() > 0.
                    {
                        tx.scroll_to_instant(scroller, 0., at.get());
                    }
                }
                if let Some(pane) = visit.last_focused() {
                    let key = if visit.kept(pane).is_some_and(|kept| kept.in_box) {
                        let chat = ChatRef::Quick(&visit.shown.chat);
                        crate::chat::composer::chat_words_key(pane, chat)
                    } else {
                        crate::holder::pane_key(pane)
                    };
                    crate::ui::focus(tx, key);
                }
            }
            return;
        }
        let Some(kept) = self.windows.get_mut(window).kept.take() else {
            return;
        };
        for (pane, (row, at)) in kept.rows {
            tx.scroll_key_to(format!("rows-{pane}/{row}"), at);
        }
        if back
            && let Some(pane) = kept.pane
            && self.shown_panes(window).iter().any(|(id, _)| *id == pane)
        {
            crate::ui::focus(tx, crate::holder::pane_key(pane));
        }
        // The page's panes are in sight again, and read what is due.
        self.wake_for_poll();
    }

    /// Whether the title-bar arrow of the window `which` can go in this
    /// direction now.
    pub(crate) fn can_go(&self, which: impl Which, forward: bool) -> bool {
        let history = &self.windows.get(which).pages.history;
        !self.history_blocked(which)
            && if self.quick_history(which) {
                !forward && !crate::rail::panel::holds_keys(self, which)
            } else if forward {
                history.can_go_forward()
            } else {
                history.can_go_back()
            }
    }

    /// A session sits above the page, not in the saved page history. Back
    /// still goes to a dialog or the notices panel when it covers the
    /// session. A dialog the session's own panes opened is no step of that
    /// history either: Back closes it ([`Self::quick_back`]).
    pub(super) fn quick_history(&self, which: impl Which) -> bool {
        let window = self.windows.get(which);
        let visits = |dialog: &crate::dialog::Dialog| dialog.of_visit().is_some();
        window.dialog.as_ref().is_none_or(visits)
            && !window.notices_panel.is_open()
            && self.covered(which)
    }

    /// Back in the window `tx` runs in, where [`Self::quick_history`] says a
    /// quick session takes it: closes the dialog its panes opened, or else
    /// steps back in the session's area.
    pub(super) fn quick_back(&mut self, tx: &mut Tx) {
        if self.windows.get(tx.window_key()).dialog.is_some() {
            crate::dialog::close(self, tx);
        } else {
            crate::rail::quick_area::back(self, tx);
        }
    }

    /// Before a poll reads anything, keeps every covered window to what its
    /// page still holds: pane letters shown before the session opened are put
    /// away, and the chats its scrolled Chat panes go back to are noted, or
    /// let go once their pane, their session or the copy they stood in has
    /// gone. Every window's poll does this for all of them, since a covered
    /// window at rest draws no frame of its own. Returns those chats, of
    /// every window, until the page that shows each follows it again.
    pub(super) fn settle_covered(&mut self) -> HashSet<Key> {
        for window in self.windows.ids() {
            if !self.covered(window) {
                continue;
            }
            if *self.windows.get(window).pane_letters {
                *self.windows.get_mut(window).pane_letters = false;
            }
            let page = self.view_of(window).id.clone();
            let shown: Vec<(String, Key)> = self
                .shown_chat_panes(window)
                .into_iter()
                .filter_map(|(pane, agent, _)| {
                    let key = self.data.chat_of(agent)?;
                    self.data.transcripts.of(&key)?;
                    Some((Subject::Alfonso(agent.to_owned()).viewport(pane), key))
                })
                .collect();
            self.windows
                .get_mut(window)
                .chat_retention
                .keep_covered(page, shown);
        }
        self.windows
            .iter()
            .flat_map(|window| window.chat_retention.covered_chats().cloned())
            .collect()
    }
}
