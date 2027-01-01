//! Each window's readers of the chats its panes show: which chat a pane
//! reads, the level and width it is drawn at, and what the person opened in
//! it. Two panes on one chat, or two windows on one page, read it each at
//! its own place, whether or not the person chose a level for either.
//!
//! A quick session's Chat pane has a reader like any other, kept under its
//! visit and the number the pane is drawn under rather than under a page. So
//! has the transcript a dialog shows over a page (a run's, a chart step's or
//! a delegated worker's), under the page and the one number every dialog
//! draws its transcript under.

use alfonso_chat::list::screens::Reading;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::quick_chat::listed_computer;

use super::*;
use crate::chat::items::Said;
use crate::chat::pane::PartsNow;
use crate::chat::rows::{Parts, Thing};
use crate::source::quick_sessions::area;

/// What a reader is kept under: the page and the pane of its chat, and whose
/// chat it is. So a pane that shows another chat for a while finds its place
/// again, and two dialogs one over the other have a reader each.
pub(crate) type ReaderKey = (String, u64, String);

/// How long after something arrived a chat's rows may still move, in seconds.
/// Rune lets rows go at a limited speed: a whole pane of them that folds away
/// takes most of this.
const GLIDES: f64 = 2.;

/// How far a pane had followed its chat at the last look.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Followed {
    /// Which reader it was. Another one shows another chat, or this one anew.
    pub(super) born: u64,
    /// How often something had arrived in it.
    count: u64,
    /// Its rows were what the chat's watch said then, not a kept copy.
    current: bool,
}

/// A pane whose rows still move for something that arrived.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glide {
    /// How often the person had changed what the pane shows
    /// ([`PaneChat::turned`]). A change of theirs lands at once.
    pub(crate) turned: u64,
    /// Until when, by the window's clock.
    until: f64,
}

/// The reply that a part of a chat is, if it is one. Words that the person
/// stopped the Fonso at aren't: the model doesn't have them.
fn reply_of(part: &crate::chat::rows::Part) -> Option<&Said> {
    if part.stopped {
        return None;
    }
    match &part.what {
        Thing::Item(item) => match &**item {
            Item::Said(said) | Item::Reply(said) => Some(said),
            _ => None,
        },
        Thing::Entry(_) => None,
    }
}

impl App {
    /// The key of pane `pane`'s reader in the window `which`: the page it
    /// shows and the pane, or for a quick session's pane its visit and the
    /// pane.
    pub(crate) fn pane_chat_key(&self, which: impl Which, pane: u64) -> (String, u64) {
        let window = self.windows.get(which);
        let visit = Shown::peek(&window.quick_visit)
            .as_ref()
            .filter(|visit| visit.holds(pane));
        let shown = match visit {
            Some(visit) => visit.readers_key(),
            None => Shown::peek(&window.pages).shown.clone(),
        };
        (shown, pane)
    }

    /// The chat that pane `pane` of the window `which` draws from its list while
    /// it shows `agent`. A Fonso on the move has no session for a while, and its
    /// pane keeps the chat it had. None for a Fonso that never had one.
    pub(super) fn chat_in_pane(&self, which: impl Which, pane: u64, agent: &str) -> Option<Key> {
        #[cfg(test)]
        if self.draws_samples {
            return None;
        }
        if let Some(chat) = self.data.chat_of(agent) {
            return Some(chat);
        }
        let which = self.windows.id_of(which);
        let key = self.reader_key(which, pane, agent);
        let reader = ShownBy::peek(&self.windows.get(which).pane_chats).get(&key)?;
        let chat = &reader.listed()?.draws.of.chat;
        self.data.held_chat_list(chat)?;
        Some(chat.clone())
    }

    /// What the reader of `subject` in pane `pane` is kept under.
    pub(crate) fn reader_key(&self, which: impl Which, pane: u64, subject: &str) -> ReaderKey {
        let (page, pane) = self.pane_chat_key(which, pane);
        (page, pane, subject.to_owned())
    }

    /// The parts that the rows of pane `pane` are made from. None while the
    /// rows are behind the chat, which they are at most until the next poll:
    /// nothing can be looked up in them, or changed, before that.
    pub(crate) fn chat_parts(
        &self,
        which: impl Which,
        pane: u64,
        subject: &str,
    ) -> Option<PartsNow<'_>> {
        let window = self.windows.id_of(which);
        let key = self.reader_key(window, pane, subject);
        let readers = ShownBy::peek(&self.windows.get(window).pane_chats);
        let reader = readers.get(&key)?;
        if reader.listed().is_none() {
            return Some(reader.own_parts());
        }
        let place = chat_screens::SpotPlace::Pane(pane);
        let screen = self
            .chat_screens
            .screen_at(chat_screens::Spot { window, place })?;
        let drawn = self.data.chat_drawn.of(screen);
        let drawn = drawn.filter(|drawn| reader.is_of(drawn))?;
        Some(PartsNow::Listed(drawn.shown().making().parts()))
    }

    /// The reader of pane `pane` in the window `which`, while the pane shows
    /// `subject`. None before the poll that first sees the pane there.
    pub(crate) fn chat_of(
        &self,
        which: impl Which,
        pane: u64,
        subject: &Subject,
    ) -> Option<&PaneChat> {
        self.chat_reader(which, pane, subject.key())
    }

    pub(crate) fn chat_reader(
        &self,
        which: impl Which,
        pane: u64,
        subject: &str,
    ) -> Option<&PaneChat> {
        let key = self.reader_key(which, pane, subject);
        ShownBy::of(&self.windows.get(which).pane_chats, &key).get(&key)
    }

    /// [`Self::chat_of`] without a read Rune records, for a row of the chat's
    /// list as it is built: what the row takes from the chat is among the
    /// inputs Rune keeps the row by.
    pub(crate) fn peek_chat(
        &self,
        which: impl Which,
        pane: u64,
        subject: &Subject,
    ) -> Option<&PaneChat> {
        let key = self.reader_key(which, pane, subject.key());
        ShownBy::peek(&self.windows.get(which).pane_chats).get(&key)
    }

    /// Changes the reader of pane `pane`, which is handed the parts its rows
    /// are made from. Nothing happens where the pane doesn't show the chat
    /// `subject`, or doesn't have its rows yet ([`Self::chat_parts`]).
    pub(crate) fn edit_chat_reader(
        &mut self,
        which: impl Which,
        pane: u64,
        subject: &str,
        edit: impl FnOnce(&mut PaneChat, &Parts),
    ) {
        let window = self.windows.id_of(which);
        if self.chat_parts(window, pane, subject).is_none() {
            return;
        }
        let key = self.reader_key(window, pane, subject);
        // Taken out for the change, because it reads parts that the app holds.
        let readers = ShownBy::quiet(&mut self.windows.get_mut(window).pane_chats);
        let Some(mut reader) = readers.remove(&key) else {
            return;
        };
        if reader.listed().is_some() {
            let place = chat_screens::SpotPlace::Pane(pane);
            let spot = chat_screens::Spot { window, place };
            let screen = self.chat_screens.screen_at(spot);
            if let Some(drawn) = screen.and_then(|screen| self.data.chat_drawn.of(screen)) {
                edit(&mut reader, drawn.shown().making().parts());
            }
        } else {
            reader.edit_with_own_parts(edit);
        }
        ShownBy::apply_key(
            &mut self.windows.get_mut(window).pane_chats,
            &key,
            |store| store.insert(key.clone(), reader).is_none(),
        );
    }

    /// Changes what a pane's reader keeps beside what is drawn, such as the
    /// rows in sight or the pages it asked for, so nothing is drawn again.
    /// Returns whether `edit` changed anything.
    pub(super) fn note_in_chat_reader(
        &mut self,
        which: impl Which,
        pane: u64,
        subject: &str,
        edit: impl FnOnce(&mut PaneChat) -> bool,
    ) -> bool {
        let key = self.reader_key(which, pane, subject);
        ShownBy::quiet(&mut self.windows.get_mut(which).pane_chats)
            .get_mut(&key)
            .is_some_and(edit)
    }

    pub(crate) fn pick_chat_ring(
        &mut self,
        which: impl Which,
        pane: u64,
        agent: &str,
        id: Option<String>,
    ) {
        let key = self.reader_key(which, pane, agent);
        // The ring writes only the bar's cell and the rows it leaves and enters.
        if let Some(reader) =
            ShownBy::quiet(&mut self.windows.get_mut(which).pane_chats).get_mut(&key)
        {
            reader.pick_ring(id);
        }
    }

    /// The chat that is read under the subject with this key, for a Fonso's own
    /// chat or for what a window shows.
    pub(crate) fn reading_of(&self, subject: &str) -> Option<Reading> {
        if let Some(chat) = self.data.chat_of(subject) {
            return Some(Reading::own(&chat));
        }
        let quick = self.quick_chats_in_sight().into_iter();
        let quick = quick.map(|(subject, chat)| (subject, chat.listed()));
        let mut shown = quick.chain(self.transcripts_in_sight());
        let (subject, chat) = shown.find(|(shown, _)| shown.key() == subject)?;
        Some(chat_beside::OnScreen::new(&chat, subject).of)
    }

    /// Whether something of the chat of `subject` is held: its list, or a chat
    /// that a sample made.
    pub(crate) fn holds_chat(&self, subject: &str) -> bool {
        match self.reading_of(subject) {
            Some(of) => self.data.chat_list(&of.chat).is_some(),
            None => ShownBy::of(&self.chats, subject).contains_key(subject),
        }
    }

    /// Whether the chat is a recording, which takes no messages and quotes.
    pub(crate) fn chat_is_recorded(&self, subject: &str) -> bool {
        match self.reading_of(subject) {
            Some(of) => self.chats_beside.is_recorded(&of.chat),
            None => self.held_chat(subject).is_some_and(|chat| chat.recorded),
        }
    }

    /// The name of the first row in pane `pane` that shows the stored message
    /// `message`.
    pub(crate) fn row_for(
        &self,
        which: impl Which,
        pane: u64,
        subject: &Subject,
        message: &str,
    ) -> Option<String> {
        let which = self.windows.id_of(which);
        let parts = self.chat_parts(which, pane, subject.key())?;
        let reader = self.chat_of(which, pane, subject)?;
        reader.row_for(message, &parts).map(str::to_owned)
    }

    /// The words of a wait that counts down at the chat's end. Reading them
    /// follows this one line alone.
    pub(crate) fn chat_countdown(&self, subject: &str) -> &str {
        let listed = self.reading_of(subject);
        if let Some(beside) = listed.and_then(|of| self.chats_beside.of(&of)) {
            return beside.countdown.as_str();
        }
        ""
    }

    /// The words of the newest reply that pane `pane` has of its chat.
    pub(crate) fn newest_reply(
        &self,
        which: impl Which,
        pane: u64,
        subject: &str,
    ) -> Option<String> {
        let parts = self.chat_parts(which, pane, subject)?;
        parts
            .iter()
            .filter_map(reply_of)
            .last()
            .map(Said::quote_text)
    }

    /// Whether pane `pane` has a reply of its chat to quote.
    pub(crate) fn has_reply(&self, which: impl Which, pane: u64, subject: &str) -> bool {
        let parts = self.chat_parts(which, pane, subject);
        parts.is_some_and(|parts| parts.iter().any(|part| reply_of(part).is_some()))
    }

    /// The chat panes the window `which` draws, each with its Alfonso and
    /// its detail setting.
    pub(crate) fn shown_chat_panes(&self, which: impl Which) -> Vec<(u64, &str, Option<Detail>)> {
        let root = &self.view_of(which).root;
        self.shown_panes(which)
            .into_iter()
            .filter_map(|(pane, part)| {
                (part == views::Component::Chat).then_some(())?;
                let (_, agent) = root.pane_subject(pane)?;
                Some((pane, agent, root.chat_detail(pane)))
            })
            .collect()
    }

    pub(crate) fn following_chat_panes(&self, which: impl Which) -> HashSet<(String, u64, String)> {
        let page = &self.view_of(which).id;
        self.chat_panes_in_sight(which)
            .into_iter()
            .filter(|(_, _, detail)| detail.is_none_or(|detail| detail.level.is_none()))
            .map(|(pane, agent, _)| (page.clone(), pane, agent.to_owned()))
            .collect()
    }

    pub(super) fn chat_default_for(&self, agent: &str) -> Level {
        if self.data.profile.was_read() {
            self.data.profile.level()
        } else if self.model.source == Source::Sample {
            // Disconnected examples already name the level they illustrate.
            self.held_chat(agent)
                .map_or(*self.opens_at, |chat| chat.made_at)
        } else {
            *self.opens_at
        }
    }

    /// Whether some chat pane on `agent`, in any window, hides the work, so
    /// its line at the chat's end names what the Alfonso does now. Another
    /// pane on the chat may show the work at the same time.
    pub(crate) fn some_chat_pane_hides_work(&self, agent: &str) -> bool {
        self.windows
            .ids()
            .into_iter()
            .flat_map(|window| self.chat_panes_in_sight(window))
            .filter(|(_, subject, _)| *subject == agent)
            .any(|(_, _, detail)| {
                let level = detail
                    .unwrap_or_default()
                    .resolve(self.chat_default_for(agent))
                    .level;
                self.chat_levels.view(level).stretches == Stretches::Hidden
            })
    }

    /// Whether the chat of a quick session hides the work, so its line at the end
    /// names what the session does now.
    pub(super) fn quick_chat_hides_work(&self, subject: &Subject) -> bool {
        subject.quick_chat().is_some_and(|chat| {
            let level = self.data.quick_sessions.chats.level_of(chat);
            self.chat_levels.view(level).stretches == Stretches::Hidden
        })
    }

    /// The Chat pane of the quick session the window `which` shows: its number,
    /// the chat, and how it is shown.
    pub(super) fn quick_chat_pane(
        &self,
        which: impl Which,
    ) -> Option<(u64, QuickChatKey, ResolvedDetail)> {
        let visit = area::visit(self, which)?;
        let chat = visit.shown.chat.clone();
        let detail = ResolvedDetail {
            level: self.data.quick_sessions.chats.level_of(&chat),
            width: visit.width,
        };
        Some((visit.chat_pane(), chat, detail))
    }

    /// Keeps every chat pane of the window `which` to its chat and to how it is
    /// shown, for a press that changes either.
    pub(crate) fn sync_chat_panes(&mut self, which: impl Which) -> bool {
        let (drawn, _) = self.draw_chat_lists();
        self.sync_held_panes_of(which) || drawn
    }

    /// The part of [`Self::sync_chat_panes`] for the chats that aren't drawn
    /// from a list.
    pub(super) fn sync_held_panes_of(&mut self, which: impl Which) -> bool {
        self.sync_page_chat_panes(which)
    }

    /// Drops each window's readers of panes it no longer shows. A dialog's
    /// transcript keeps its reader while its chat is held, for when the dialog
    /// over it closes. So does a pane that shows another chat for now and a quick
    /// session that was left: it comes back to the place it was read at. Where the
    /// person read further up, that holds also once the feed has let go of the
    /// chat, which leaves the reader without rows.
    pub(super) fn drop_unshown_chats(&mut self) -> bool {
        let panes: Vec<(WindowId, HashSet<ReaderKey>)> = self
            .windows
            .ids()
            .into_iter()
            .map(|window| {
                let panes = self
                    .shown_chat_panes(window)
                    .into_iter()
                    .map(|(pane, agent, _)| self.reader_key(window, pane, agent))
                    .collect();
                (window, panes)
            })
            .collect();
        let mut dropped = false;
        let views: HashSet<&str> = self
            .pages
            .views()
            .iter()
            .map(|page| page.id.as_str())
            .collect();
        for (window, panes) in panes {
            let has_dialog = Shown::peek(&self.windows.get(window).dialog).is_some();
            let stays = |key: &ReaderKey, reader: &PaneChat| {
                let Some(listed) = reader.listed() else {
                    return false;
                };
                // A page that is gone never shows its panes again, and neither does
                // a dialog that was closed. One can come back from under another.
                let of = &listed.draws.of;
                let may_come_back = if key.1 == crate::dialog::work::PANE {
                    has_dialog
                } else {
                    listed_computer(&of.chat).is_some() || views.contains(key.0.as_str())
                };
                let is_dialog = key.1 == crate::dialog::work::PANE;
                let has_place = !is_dialog && !reader.stands.at_end;
                may_come_back && (has_place || self.data.held_chat_list(&of.chat).is_some())
            };
            let unshown: Vec<_> = ShownBy::peek(&self.windows.get(window).pane_chats)
                .iter()
                .filter(|(key, reader)| !panes.contains(*key) && !stays(key, reader))
                .map(|(pane, _)| pane.clone())
                .collect();
            let readers = &mut self.windows.get_mut(window).pane_chats;
            for pane in &unshown {
                ShownBy::quiet(readers).remove(pane);
                ShownBy::forget(readers, pane);
            }
            dropped |= !unshown.is_empty();
            let data = &self.data;
            let readers = ShownBy::quiet(readers).iter_mut();
            readers
                .filter(|(key, _)| !panes.contains(*key))
                .filter(|(_, reader)| reader.has_rows())
                .filter(|(_, reader)| {
                    let listed = reader.listed();
                    listed
                        .is_some_and(|listed| data.held_chat_list(&listed.draws.of.chat).is_none())
                })
                .for_each(|(_, reader)| reader.rest());
        }
        dropped
    }

    /// Brings each chat the window `which` began to show back to where it was
    /// read, and lets what arrived in the others glide in at their ends. Rune
    /// otherwise lands a change nobody pressed for within one frame, and the
    /// words the person is reading hop with every new line. A chat only just
    /// put on screen lands whole, and so does one read further up. It also lands
    /// whole what it missed while nobody showed it, which its watch brings a
    /// moment after the copy that was kept: gliding there would run the old
    /// messages past the person.
    ///
    /// Rows that go away take several draws to close, and a draw that lands its
    /// changes would drop them at once. So every draw may glide until the rows
    /// have come to rest, whatever it is for.
    pub(super) fn glide_arrivals(&mut self, which: impl Which, tx: &mut rune::Tx) {
        let which = self.windows.id_of(which);
        let quick = self.quick_chat_pane(which);
        let quick = quick.map(|(pane, chat, _)| (pane, Subject::quick(&chat)));
        // A page that a quick session covers isn't drawn, so its chats come back
        // into sight with it.
        let fonsos = self.chat_panes_in_sight(which).into_iter();
        let fonsos = fonsos.map(|(pane, agent, _)| (pane, Subject::Alfonso(agent.to_owned())));
        let shown = fonsos.chain(quick).chain(self.shown_transcript(which));
        let readers: Vec<(ReaderKey, String)> = shown
            .map(|(pane, subject)| {
                let key = self.reader_key(which, pane, subject.key());
                (key, subject.viewport(pane))
            })
            .collect();
        let window = self.windows.get_mut(which);
        let held = ShownBy::quiet(&mut window.pane_chats);
        let mut panes = HashMap::new();
        let keys: Vec<ReaderKey> = readers.iter().map(|(key, _)| key.clone()).collect();
        for (key, viewport) in readers {
            let Some(reader) = held.get_mut(&key) else {
                continue;
            };
            // It has nothing yet to stand at. It comes into sight with its rows.
            if reader.awaits_its_place() {
                continue;
            }
            let pane = key.1;
            let (born, count) = reader.arrivals();
            let listed = reader.listed();
            let now = Followed {
                born,
                count,
                current: listed.is_none_or(|it| self.data.chat_is_current(&it.draws.of.chat)),
            };
            let before = window.chat_arrivals.get(&pane).copied();
            let came = before.is_none_or(|before| before.born != now.born);
            // One that is a list was told so before its rows were made.
            if reader.listed().is_none() && !came && reader.has_rows() {
                let away = window.chat_ring_positions.at_end(&viewport).offered();
                reader.stands.at_end = !away;
            }
            let moves = (came, before.is_some());
            chat_screens::stand(reader, &key, viewport, moves, which, tx);
            panes.insert(pane, now);
        }
        let before = std::mem::replace(&mut window.chat_arrivals, panes.clone());
        #[cfg(test)]
        if !crate::chat::pane::ARRIVALS_GLIDE.get() {
            return;
        }
        let held = ShownBy::peek(&window.pane_chats);
        let clock = tx.clock();
        let glide_of = |key: &ReaderKey| {
            let (pane, turned) = (key.1, held.get(key)?.turned());
            let (then, now) = before.get(&pane).zip(panes.get(&pane))?;
            if then.born != now.born {
                return None;
            }
            if then.count < now.count {
                if !then.current {
                    return None;
                }
                let until = clock + GLIDES;
                return Some((pane, Glide { turned, until }));
            }
            let glide = window.chat_gliding.get(&pane)?;
            let goes_on = glide.turned == turned && clock < glide.until;
            goes_on.then_some((pane, *glide))
        };
        let gliding: HashMap<u64, Glide> = keys.iter().filter_map(glide_of).collect();
        for (pane, glide) in &gliding {
            tx.grow_visible_tail(crate::chat::pane::rows_key(*pane));
            // Once they rest, a draw for another reason moves nothing any more.
            tx.wake_at(glide.until);
        }
        window.chat_gliding = gliding;
    }

    /// Keeps the readers of the chats that a sample handed in whole, for the
    /// Fonsos that have no session. Those of every other chat take what their
    /// lists say ([`Self::draw_chat_lists`]).
    fn sync_page_chat_panes(&mut self, which: impl Which) -> bool {
        let page = self.view_of(which).id.clone();
        let shown: Vec<_> = self
            .shown_chat_panes(which)
            .into_iter()
            .filter(|(pane, agent, _)| self.chat_in_pane(which, *pane, agent).is_none())
            .map(|(pane, agent, detail)| {
                (
                    (page.clone(), pane, agent.to_owned()),
                    detail
                        .unwrap_or_default()
                        .resolve(self.chat_default_for(agent)),
                    self.agent(agent).is_some(),
                )
            })
            .collect();
        let mut changed = false;
        // The keyboard's stops are used by key handlers, not by any draw.
        let held = ShownBy::quiet(&mut self.chats);
        for ((_, _, agent), _, has_alfonso) in &shown {
            if let Some(chat) = held.get_mut(agent) {
                chat.sync_ring_controls(*has_alfonso, &self.data.ask_calls);
            }
        }
        // Quietly: what a pane draws is in its reader, and the chats only
        // feed the readers here.
        let chats = ShownBy::quiet(&mut self.chats);
        let levels = Shown::peek(&self.chat_levels);
        let window = self.windows.get_mut(which);
        ShownBy::apply(&mut window.pane_chats, |store| {
            let mut written = Vec::new();
            let mut words = false;
            for (key, detail, _) in shown {
                let agent = &key.2;
                let values = levels.view(detail.level);
                // A chat that is gone leaves no rows of it behind.
                let gone = !chats.contains_key(agent);
                let made = store.get(&key).is_none_or(|reader| {
                    reader.listed().is_some() || (gone && reader.holds_anything())
                });
                if made {
                    let reader = PaneChat::new(agent.clone(), detail, values.clone());
                    store.insert(key.clone(), reader);
                    written.push(key.clone());
                }
                let reader = store.get_mut(&key).expect("made above");
                if let Some(chat) = chats.get_mut(agent) {
                    reader.note_unseen(self.data.moved_away(agent).is_some());
                    let synced = reader.sync(chat, detail, values);
                    words |= synced.any;
                    if synced.pane && written.last() != Some(&key) {
                        written.push(key);
                    }
                } else if reader.set_own_detail(detail, values) && written.last() != Some(&key) {
                    written.push(key);
                }
            }
            changed = words || !written.is_empty();
            Change::Keys(written)
        });
        changed
    }

    pub(crate) fn detail_of(&self, which: impl Which, pane: u64, agent: &str) -> ResolvedDetail {
        self.chat_reader(which, pane, agent)
            .map(|reader| ResolvedDetail {
                level: reader
                    .listed()
                    .and_then(|listed| listed.target_level)
                    .unwrap_or(reader.level),
                width: reader.width,
            })
            .unwrap_or_else(|| ResolvedDetail {
                level: self.chat_default_for(agent),
                ..ResolvedDetail::default()
            })
    }
}
