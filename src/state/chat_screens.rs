//! What all windows show of the chats that are read as one list each.
//!
//! The feed (`source/chat_list.rs`) reads what is on a screen and what comes next
//! to it. A screen is any place that shows part of a chat: a pane with its
//! rows, or a reader that has its messages ([`Data::messages`]), such as the
//! dialog of a call. In each poll every one of them says what it shows
//! ([`ChatScreens::says`]), and one that said nothing has gone.

use std::collections::HashMap;

use alfonso_chat::list::follow::{Screen, Sees, Target};
use alfonso_chat::list::screens::{Draws, Part, Reading};
use alfonso_chat::list::shared::View;

use super::chat_beside::OnScreen;
use super::chat_readers::ReaderKey;
use super::*;
use crate::chat::pane::listed::{EARLIER_DELAY, Lines, Opening};
use crate::chat::pane::place::{Coming, Moves, Place, Shows, Stands};
use crate::source::chat_list::{AheadPane, AheadScreens, FindId, QuickRoutes, copies_folder};
use crate::source::chat_messages::Around;
use crate::source::reach::QuickLink;
use alfonso_core::wire::quick_chat::QuickChatKey;

/// One place that shows part of a chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Spot {
    pub(crate) window: WindowId,
    pub(crate) place: SpotPlace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum SpotPlace {
    /// A pane that draws the chat's rows, by its number.
    Pane(u64),
    /// A pane that reads the chat's messages and draws none of its rows: the step
    /// log, the map of the context. A chat's own tab can turn to one of these. Its
    /// screen has to go then. As long as it is there, whoever asks which run goes on
    /// and which model answers is told what the rows were last drawn from.
    Reader(u64),
    /// The dialog this deep in the window's stack.
    Dialog(usize),
    /// The list of steps beside the transcript in the dialog this deep.
    Steps(usize),
    /// One speculative screen for the app, not a place a window draws.
    Ahead,
}

/// The numbers of the screens, and what they said since the poll began.
#[derive(Default)]
pub(crate) struct ChatScreens {
    /// Each with whether it said something in this poll.
    numbers: HashMap<Spot, (Screen, bool)>,
    /// Which reader each pane had last.
    readers: HashMap<Spot, ReaderKey>,
    last: u64,
    shows: Vec<(Screen, Key, Sees)>,
    reads: Vec<(Key, Around)>,
    quick: QuickRoutes,
    /// The highest message each chat's context maps have asked for so far, by
    /// the name of its list, whichever windows show them. What is above it is
    /// asked for only once the maps know the state of everything below.
    pub(crate) map_tops: HashMap<Key, String>,
    /// Where a test has the copies of chats go.
    #[cfg(test)]
    pub(crate) copies: Option<std::path::PathBuf>,
    /// What was said in the last poll.
    #[cfg(test)]
    pub(crate) said: Vec<(Screen, Key, Sees)>,
}

/// One pane on a chat, and how it shows it: a Fonso's, a quick session's, or the
/// transcript of a run or a worker in a dialog.
struct Pane {
    window: WindowId,
    pane: u64,
    key: ReaderKey,
    on: OnScreen,
    detail: ResolvedDetail,
    settings: crate::chat::levels::View,
}

impl Pane {
    fn spot(&self) -> Spot {
        Spot {
            window: self.window,
            place: SpotPlace::Pane(self.pane),
        }
    }

    /// What it asks the screens for when it stands in this part.
    fn draws(&self, part: Part) -> Draws {
        // The conversation alone comes from the Simple view, whose list is
        // short even where the Fonso works by itself for hours.
        let view = match self.settings.shows_no_work() {
            true => View::Simple,
            false => View::Full,
        };
        Draws {
            of: self.on.of.clone(),
            view,
            thinking: self.settings.kind(Kind::Thinking).show,
            part,
        }
    }
}

impl ChatScreens {
    /// The number of the screen at `spot`, if it has one.
    pub(crate) fn screen_at(&self, spot: Spot) -> Option<Screen> {
        self.numbers.get(&spot).map(|(screen, _)| *screen)
    }

    /// The pane at `spot` shows the chat of this reader. Says whether it showed
    /// something else until now, or nothing.
    fn comes(&mut self, spot: Spot, reader: &ReaderKey) -> bool {
        let had = self.readers.get(&spot) == Some(reader);
        if !had {
            self.readers.insert(spot, reader.clone());
        }
        !had
    }

    /// The number of the screen at `spot`, the same for as long as it says
    /// something in every poll.
    pub(crate) fn number(&mut self, spot: Spot) -> Screen {
        let (screen, said) = self.numbers.entry(spot).or_insert_with(|| {
            self.last += 1;
            (Screen(self.last), false)
        });
        *said = true;
        *screen
    }
}

/// For what shows a part of a chat without being a pane on it, and for quick
/// sessions.
impl ChatScreens {
    /// `spot` shows this of `chat`.
    pub(crate) fn says(&mut self, spot: Spot, chat: Key, sees: Sees) -> Screen {
        let screen = self.number(spot);
        self.shows.push((screen, chat, sees));
        screen
    }

    /// `spot` has the messages of the chat's end, or around an entry, and
    /// `between` are the first and the last entry it has in sight
    /// (`Messages::entries_of`), none before it has any. `at_end` says that it
    /// stands at the chat's end and goes along when more comes. The poll gives
    /// it what it reads as [`Data::messages`].
    pub(crate) fn reads(
        &mut self,
        spot: Spot,
        chat: Key,
        around: Around,
        between: Option<(String, String)>,
        at_end: bool,
    ) -> Screen {
        // Until it has the entries it reads, it names the place it goes to, or
        // goes to the end.
        let at_end = at_end || (between.is_none() && around.is_none());
        let between = between.or_else(|| around.clone().map(|at| (at.clone(), at)));
        let read = (chat.clone(), around);
        if !self.reads.contains(&read) {
            self.reads.push(read);
        }
        let view = View::Full;
        let sees = Sees {
            view,
            at_end,
            between,
        };
        self.says(spot, chat, sees)
    }

    /// `chat` is on a screen under its [`QuickChatKey::listed`] name, and is
    /// read over this link, or nowhere without one.
    // No test says one.
    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn quick(&mut self, chat: &QuickChatKey, link: Option<QuickLink>) {
        let held = self.quick.entry(chat.listed()).or_default();
        if held.is_none() {
            *held = link;
        }
    }
}

impl ChatScreens {
    /// Ends the poll: hands what was said to `then`, and gives the numbers of
    /// those that said nothing, which are forgotten.
    pub(crate) fn told(
        &mut self,
        then: impl FnOnce(&[(Screen, Key, Sees)], &QuickRoutes, &[(Key, Around)]),
    ) -> Vec<Screen> {
        then(&self.shows, &self.quick, &self.reads);
        #[cfg(test)]
        self.said.clone_from(&self.shows);
        self.shows.clear();
        self.reads.clear();
        self.quick.clear();
        let mut gone = Vec::new();
        self.numbers.retain(|_, (screen, said)| {
            let stays = std::mem::replace(said, false);
            if !stays {
                gone.push(*screen);
            }
            stays
        });
        let numbers = &self.numbers;
        self.readers.retain(|spot, _| numbers.contains_key(spot));
        gone
    }
}

impl App {
    /// Has the copies of chats go where this run and its windows allow it.
    fn place_chat_copies(&mut self) {
        let looks_only = self.windows.iter().any(|window| window.gate.looks_only());
        let folder = copies_folder(self.run(), looks_only || self.sample());
        #[cfg(test)]
        let folder = folder.or(self.chat_screens.copies.clone().filter(|_| !looks_only));
        self.data.keep_chat_lists_in(folder.as_deref());
        let none = self.panes.computers.account.is_in_none();
        self.data.chats_without_account(none);
    }

    /// Has the feed read what every window shows of the chats, and makes the
    /// messages of those that are read as such. Once in every poll, after the
    /// answers were taken in. True when a window may draw something else now.
    pub(super) fn poll_chat_screens(&mut self) -> bool {
        let before = crate::shown::write_stamp();
        self.place_chat_copies();
        let panes = self.ask_for_chats();
        let run = self.run();
        let may_read = self.live.is_some()
            && run.has_real_window()
            && !run.looks_only()
            && !run.draws_pictures()
            && !self.sample()
            && !self.windows.iter().any(|window| window.gate.looks_only());
        let mut ahead = Vec::new();
        for (screen, pane, sees) in panes {
            if may_read
                && sees.view == View::Full
                && sees.between.is_some()
                && !pane.on.subject.read_only()
            {
                ahead.push(AheadPane {
                    chat: pane.on.of.chat.clone(),
                    focused: *self.windows.get(pane.window).focused_pane == Some(pane.pane),
                });
            }
            self.chat_screens
                .shows
                .push((screen, pane.on.of.chat, sees));
        }
        for (_, chat) in self.quick_chats_in_sight() {
            let link = crate::source::reach::quick_chat_link(self, &chat);
            self.chat_screens.quick(&chat, link);
        }
        crate::panes::step_log::say_reads(self);
        crate::panes::context_map::say_reads(self);
        let mut screens = std::mem::take(&mut self.chat_screens);
        let ahead = may_read.then(|| AheadScreens {
            screen: screens.number(Spot {
                window: self.windows.first_id(),
                place: SpotPlace::Ahead,
            }),
            panes: &ahead,
        });
        crate::dialog::call::say_what_is_read(self, &mut screens);
        // The rail can open Stop everything without a pane on that chat. Its
        // entry tells the dialog whether it can offer a hold, even when idle.
        for window in self.windows.ids() {
            let state = self.windows.get(window);
            if let Some(crate::dialog::Dialog::StopEverything(opened)) = Shown::peek(&state.dialog)
            {
                let place = SpotPlace::Dialog(Shown::peek(&state.covered_dialogs).len());
                screens.says(
                    Spot { window, place },
                    opened.key.clone(),
                    Sees {
                        view: View::Simple,
                        at_end: true,
                        between: None,
                    },
                );
            }
        }
        let live = Shown::quiet(&mut self.live).as_mut();
        let data = &mut self.data;
        let mut told = false;
        let gone = screens.told(|shows, quick, reads| {
            if let Some(live) = live {
                live.show_chat_lists(data, shows, quick, ahead);
            } else {
                #[cfg(any(test, feature = "tooling"))]
                data.show_sample_lists(shows);
            }
            let before = ShownBy::version(&data.chat_messages);
            data.tell_chats(reads);
            told = ShownBy::version(&data.chat_messages) != before;
        });
        for screen in gone {
            self.data.chat_drawn.leaves(screen);
        }
        for chat in self.data.chat_drawn.forget_unseen(self.reveal_clock()) {
            self.rest_readers_of(&chat);
        }
        self.chat_screens = screens;
        // With a connection the feed does this after it has taken the answers in.
        if Shown::peek(&self.live).is_none() {
            self.data.settle_listed(&mut self.chat_files);
        }
        let data = &self.data;
        self.chats_beside
            .keep(|chat| data.held_chat_list(chat).is_some());
        if told {
            // The readers look at their messages in the next poll: they asked
            // for more of the chat, or something of it is different.
            self.wake_for_poll();
        }
        crate::panes::step_log::settle(self);
        crate::shown::write_stamp() != before
    }

    /// Lets go of the rows that panes keep of `of`, which none of them has shown
    /// for a while.
    fn rest_readers_of(&mut self, of: &Reading) {
        for window in self.windows.iter_mut() {
            // Nothing in sight is drawn from them.
            let readers = ShownBy::quiet(&mut window.pane_chats).values_mut();
            readers
                .filter(|reader| {
                    let listed = reader.listed();
                    listed.is_some_and(|listed| listed.draws.of == *of)
                })
                .for_each(PaneChat::rest);
        }
    }

    /// The panes in sight that show a chat. Each of them draws from the chat's
    /// list, and nothing else does.
    fn listed_panes(&self) -> Vec<Pane> {
        let windows = self.windows.ids().into_iter();
        windows
            .flat_map(|window| {
                let quick = self.quick_chat_pane(window);
                let mut panes = self.fonso_panes(window);
                panes.extend(quick.map(|(pane, chat, detail)| {
                    let on = OnScreen::new(&chat.listed(), Subject::quick(&chat));
                    self.pane_on(window, pane, on, detail)
                }));
                panes.extend(self.transcript_pane(window));
                panes
            })
            .collect()
    }

    fn pane_on(&self, window: WindowId, pane: u64, on: OnScreen, detail: ResolvedDetail) -> Pane {
        Pane {
            window,
            pane,
            key: self.reader_key(window, pane, on.subject.key()),
            settings: match on.subject.read_only() {
                // A transcript shows everything the run did, whatever the person
                // changed about the levels.
                true => detail.level.view(),
                false => Shown::peek(&self.chat_levels).view(detail.level),
            },
            on,
            detail,
        }
    }

    fn fonso_panes(&self, window: WindowId) -> Vec<Pane> {
        let panes = self.chat_panes_in_sight(window).into_iter();
        let panes = panes.filter_map(|(pane, agent, detail)| {
            let chat = self.chat_in_pane(window, pane, agent)?;
            let detail = detail.unwrap_or_default();
            let detail = detail.resolve(self.chat_default_for(agent));
            let on = OnScreen::new(&chat, Subject::Alfonso(agent.to_owned()));
            Some(self.pane_on(window, pane, on, detail))
        });
        panes.collect()
    }

    /// The transcript that a dialog of the window shows. A chart's run and a
    /// worker can stand one over the other and show the same session. The pane
    /// stays with the one it has.
    fn transcript_pane(&self, window: WindowId) -> Option<Pane> {
        use crate::dialog::work::PANE;
        let mut shown = self.shown_transcripts(window);
        let spot = Spot {
            window,
            place: SpotPlace::Pane(PANE),
        };
        let had = self.chat_screens.readers.get(&spot);
        let is_it = |(subject, _): &(Subject, Key)| had.is_some_and(|had| had.2 == subject.key());
        let at = shown.iter().position(is_it).unwrap_or(0);
        if at >= shown.len() {
            return None;
        }
        let (subject, chat) = shown.swap_remove(at);
        let detail = ResolvedDetail {
            level: Level::Everything,
            ..ResolvedDetail::default()
        };
        Some(self.pane_on(window, PANE, OnScreen::new(&chat, subject), detail))
    }

    /// The number and the subject of the transcript that a dialog of the window
    /// shows.
    pub(super) fn shown_transcript(&self, window: WindowId) -> Option<(u64, Subject)> {
        let pane = self.transcript_pane(window)?;
        Some((pane.pane, pane.on.subject))
    }

    /// Gives each pane its reader and its screen, says what the screen draws,
    /// and returns what each has in sight.
    fn ask_for_chats(&mut self) -> Vec<(Screen, Pane, Sees)> {
        let panes = self.listed_panes();
        let mut said = Vec::with_capacity(panes.len());
        for pane in panes {
            let screen = self.chat_screens.number(pane.spot());
            let comes = self.chat_screens.comes(pane.spot(), &pane.key);
            self.bring_quick_reader(&pane);
            if comes {
                self.looks_for_its_place(&pane);
            }
            self.goes_to_its_place(&pane);
            let window = self.windows.get_mut(pane.window);
            let viewport = pane.on.subject.viewport(pane.pane);
            let away = window.chat_ring_positions.at_end(&viewport).offered();
            let shown = window
                .chat_arrivals
                .get(&pane.pane)
                .map(|followed| followed.born);
            let drawn = self.data.chat_drawn.of(screen);
            let mut asks = None;
            let mut sees = Sees {
                view: View::Full,
                at_end: true,
                between: None,
            };
            ShownBy::apply_key(&mut window.pane_chats, &pane.key, |store| {
                // A Fonso that has another session has another chat.
                let is_his = |reader: &PaneChat| {
                    let listed = reader.listed();
                    listed.is_some_and(|listed| listed.draws.of == pane.on.of)
                };
                let made = !store.get(&pane.key).is_some_and(is_his);
                if made {
                    let subject = pane.key.2.clone();
                    let draws = pane.draws(Part::End);
                    let reader =
                        PaneChat::of_list(subject, pane.detail, pane.settings.clone(), draws);
                    store.insert(pane.key.clone(), reader);
                }
                let Some(reader) = store.get_mut(&pane.key) else {
                    return made;
                };
                // The ring is where the keyboard is, and that was elsewhere.
                if comes {
                    reader.pick_ring(None);
                    if let Some(listed) = reader.listed_mut() {
                        listed.bottom = false;
                        listed.earlier_at = None;
                        listed.earlier_line = false;
                        listed.opening = Opening::new();
                    }
                }
                let born = reader.arrivals().0;
                // An empty list is always at its end, which says nothing of where
                // the pane stands in the chat.
                if shown == Some(born)
                    && reader.has_rows()
                    && !reader.listed().is_some_and(|listed| listed.fading)
                {
                    reader.stands.at_end = !away;
                }
                if let Some(listed) = reader.listed_mut() {
                    listed.draws = pane.draws(listed.draws.part.clone());
                    asks = Some(listed.draws.clone());
                }
                let at_level = reader
                    .listed()
                    .is_some_and(|listed| listed.target_level == Some(pane.detail.level));
                sees = reader.has_in_sight(drawn.filter(|_| at_level));
                made
            });
            let screens = &mut self.data.chat_drawn;
            if let Some(draws) = asks
                && screens.draws(screen) != Some(&draws)
            {
                screens.shows(screen, draws);
            }
            screens.sees(screen, &sees);
            said.push((screen, pane, sees));
        }
        said
    }

    /// A session's panes have numbers of their own in each visit. The one that
    /// comes back to a session goes on where the last one of this window left it.
    fn bring_quick_reader(&mut self, pane: &Pane) {
        if pane.on.subject.quick_chat().is_none() {
            return;
        }
        let readers = &mut self.windows.get_mut(pane.window).pane_chats;
        if ShownBy::peek(readers).contains_key(&pane.key) {
            return;
        }
        let of_session = |key: &&ReaderKey| key.2 == pane.key.2;
        let left = ShownBy::peek(readers).keys().find(of_session).cloned();
        if let Some(left) = left
            && let Some(reader) = ShownBy::quiet(readers).remove(&left)
        {
            ShownBy::forget(readers, &left);
            ShownBy::apply_key(readers, &pane.key, |store| {
                store.insert(pane.key.clone(), reader);
                true
            });
        }
    }

    /// `pane` comes back into sight. Its chat went on meanwhile, so where it stood
    /// has to be looked for.
    fn looks_for_its_place(&mut self, pane: &Pane) {
        let readers = &mut self.windows.get_mut(pane.window).pane_chats;
        let Some(reader) = ShownBy::quiet(readers).get_mut(&pane.key) else {
            return;
        };
        let Stands { at_end, place, .. } = &reader.stands;
        let knows = place.as_ref().is_some_and(|place| place.shows.is_some());
        let looks = knows && !at_end;
        if let Some(listed) = reader.listed_mut()
            && listed.draws.of == pane.on.of
            && looks
        {
            listed.coming = Coming::Looks;
        }
    }

    /// Has a pane that comes back stand around what was at its top, if that is
    /// held. Between it and the chat's end something can be missing by now, and a
    /// pane that stood at the end's part would find only what is below that.
    fn goes_to_its_place(&mut self, pane: &Pane) {
        let readers = ShownBy::peek(&self.windows.get(pane.window).pane_chats);
        let reader = readers.get(&pane.key);
        let has_rows = reader.is_some_and(PaneChat::has_rows);
        let listed = reader.and_then(PaneChat::listed);
        let Some(listed) = listed.filter(|listed| listed.coming != Coming::No) else {
            return;
        };
        let coming = listed.coming;
        let stands = reader.map(|reader| &reader.stands);
        let shows = stands.and_then(|stands| {
            let place = stands.place.as_ref().filter(|_| !stands.at_end);
            place.and_then(|place| place.shows.clone())
        });
        // Whoever scrolled to the last of these rows goes to the end.
        let Some(shows) = shows else {
            self.note_in_chat_reader(pane.window, pane.pane, &pane.key.2, |reader| {
                if let Some(listed) = reader.listed_mut() {
                    listed.coming = Coming::No;
                }
                false
            });
            return;
        };
        // A chat that was let go of whole is opened anew a moment after a screen
        // shows it. Its place is looked for then.
        let Some(list) = self.data.held_chat_list(&pane.on.of.chat) else {
            return;
        };
        let held = shows.find(list.held()).map(|entry| entry.id.clone());
        let answered = self
            .data
            .chat_list_found(&pane.on.of.chat)
            .map(|(id, _)| id);
        let next = match (held, coming) {
            (Some(entry), _) => Ok(Part::Around(entry)),
            // Answered, and it still isn't there: the chat no longer has it.
            (None, Coming::Asks(own)) if answered == Some(own) => Err(None),
            // Nobody would answer now, and the pane would stay empty.
            (None, _) if !has_rows && !self.data.chat_can_be_asked(&pane.on.of.chat) => Err(None),
            (None, Coming::Asks(own)) if answered < Some(own) => return,
            // It wasn't asked for yet, or a later question took the place of that
            // one, and was answered.
            _ => Err(self.find_in_chat(&pane.on.of.chat, shows.target())),
        };
        self.note_in_chat_reader(pane.window, pane.pane, &pane.key.2, |reader| {
            let Some(listed) = reader.listed_mut() else {
                return false;
            };
            match next {
                Ok(part) => (listed.draws.part, listed.coming) = (part, Coming::No),
                Err(Some(asked)) => listed.coming = Coming::Asks(asked),
                Err(None) => {
                    reader.turns_to(Part::End);
                    reader.stands.moves = Some(Moves::End);
                }
            }
            true
        });
    }

    /// Whether a chat pane of the window `which` still asks for the place that it
    /// comes back to.
    #[cfg(test)]
    pub(crate) fn chat_waits_for_its_place(&self, which: impl Which) -> bool {
        let readers = ShownBy::peek(&self.windows.get(which).pane_chats);
        let mut readers = readers.values().filter_map(PaneChat::listed);
        readers.any(|listed| listed.coming != Coming::No)
    }

    /// Has `chat` read around `target`, whether or not something of it is held.
    /// [`Data::chat_list_found`] says what came of it, beside the number that this
    /// gives.
    pub(crate) fn find_in_chat(&mut self, chat: &Key, target: Target) -> Option<FindId> {
        match Shown::peek(&self.live).as_ref() {
            Some(live) => Some(live.find_in_chat_list(&mut self.data, chat, target)),
            #[cfg(any(test, feature = "tooling"))]
            None => Some(self.data.find_in_sample(chat, target)),
            #[cfg(not(any(test, feature = "tooling")))]
            None => None,
        }
    }

    /// Takes the pass over what came in, and hands each pane its changes.
    /// Returns whether any pane looks different, and how long until the next
    /// word or a countdown is due.
    ///
    /// This is the one place that knows the order: what is beside the chats,
    /// the pass, the lines at their ends, the panes. A press that changes how a
    /// chat is shown calls it, too, so the next frame draws the change whole.
    pub(crate) fn draw_chat_lists(&mut self) -> (bool, Option<Duration>) {
        // A pane that shows another chat than before looks different at once, also
        // when nothing of that chat is there yet.
        let before = crate::shown::write_stamp();
        let panes = self.ask_for_chats();
        crate::source::call_dialog::dialog_heads(self);
        let is_new = crate::shown::write_stamp() != before;
        if panes.is_empty() {
            return (is_new, None);
        }
        let mut chats: Vec<OnScreen> = Vec::new();
        for (_, pane, _) in &panes {
            if self.data.held_chat_list(&pane.on.of.chat).is_some() && !chats.contains(&pane.on) {
                chats.push(pane.on.clone());
            }
        }
        let reset_due = self.refresh_chat_beside(&chats);
        let (passed, mut changed) = self.pass_chat_screens(&chats);
        changed |= is_new;
        self.word_chat_lines(&chats);
        crate::source::call_dialog::list_titles(self, &chats);
        self.let_arrived_go(&chats);
        let now = self.reveal_clock();
        let mut earlier_due = None;
        for (screen, pane, _) in panes {
            let beside = self.chats_beside.of(&pane.on.of);
            let held = self.data.held_chat_list(&pane.on.of.chat);
            let drawn = self.data.chat_drawn.of(screen).zip(beside).zip(held);
            let asks = self.data.chat_drawn.draws(screen);
            let can_keep = !self.data.chat_list_is_forbidden(&pane.on.of.chat);
            let unseen = match &pane.on.subject {
                Subject::Alfonso(agent) => self.data.moved_away(agent).is_some(),
                _ => false,
            };
            let window = self.windows.get_mut(pane.window);
            let mut any = false;
            ShownBy::apply_key(&mut window.pane_chats, &pane.key, |store| {
                let Some(reader) = store.get_mut(&pane.key) else {
                    return false;
                };
                if let Some(listed) = reader.listed_mut()
                    && let Some(asks) = asks
                {
                    listed.draws.clone_from(asks);
                }
                // The rows it left with stay as they were until it has those of its
                // place. They can't be made at another level: what they were made
                // from is no longer there.
                if reader
                    .listed()
                    .is_some_and(|listed| matches!(listed.coming, Coming::Asks(_)))
                {
                    return false;
                }
                use alfonso_chat::list::shown::Edge;
                let keep_old = can_keep
                    && reader.has_rows()
                    && reader.level != pane.detail.level
                    && drawn.as_ref().is_none_or(|((drawn, _), _)| {
                        let rows = drawn.shown();
                        rows.making().things().next().is_none() && rows.above() != Edge::Whole
                    });
                let mut changed = false;
                if let Some(listed) = reader.listed_mut() {
                    if listed.target_level != Some(pane.detail.level) {
                        listed.target_level = Some(pane.detail.level);
                        listed.opening = Opening::new();
                    }
                    changed = listed.fading != keep_old;
                    listed.fading = keep_old;
                }
                if keep_old {
                    any = changed;
                    return changed;
                }
                let shown = reader.set_shown(pane.detail, pane.settings) || changed;
                let Some(((drawn, beside), held)) = drawn else {
                    any = shown;
                    return shown;
                };
                let held = held.held();
                let lines = Lines {
                    since: beside.since(),
                    doing: &beside.doing,
                    controls: &beside.controls,
                    titles: &beside.titles,
                };
                reader.note_unseen(unseen);
                let synced = reader.take_drawn(drawn, held, &lines);
                let at_end = reader.stands.at_end;
                let has_rows = reader.has_rows();
                let mut presentation = false;
                if let Some(listed) = reader.listed_mut() {
                    let waiting =
                        has_rows && at_end && listed.earlier && listed.draws.part == Part::End;
                    if waiting {
                        let since = *listed.earlier_at.get_or_insert(now);
                        let left =
                            EARLIER_DELAY.saturating_sub(now.saturating_duration_since(since));
                        if listed.room_above.get() && !left.is_zero() {
                            earlier_due = earlier_due.into_iter().chain([left]).min();
                        }
                        let show = listed.room_above.get() && left.is_zero();
                        presentation |= !listed.bottom || listed.earlier_line != show;
                        listed.bottom = true;
                        listed.earlier_line = show;
                    } else {
                        listed.earlier_at = None;
                        presentation |= std::mem::take(&mut listed.earlier_line);
                    }
                    if !has_rows && listed.known && !listed.earlier {
                        listed.opening.saw(false, true);
                    }
                    listed.opening.log(&pane.on.of.chat, listed.draws.view);
                }
                any = synced.any || shown || presentation;
                synced.pane || shown || presentation
            });
            changed |= any;
        }
        (
            changed,
            passed
                .due
                .into_iter()
                .chain(reset_due)
                .chain(earlier_due)
                .min(),
        )
    }

    /// Lets the messages go that their chat's list has, once no pane draws one
    /// of them as unsent any more.
    fn let_arrived_go(&mut self, chats: &[OnScreen]) {
        let screens = &self.data.chat_drawn;
        self.data.chat_arrived.retain(|sent| {
            let chat = (sent.harness.clone(), sent.session.clone());
            let own = Reading::own(&chat);
            chats.iter().any(|shown| shown.of == own) && screens.draws_unsent(&chat, &sent.id)
        });
    }

    /// Takes pane `pane` to the end of its chat, for a press. If the pane stands
    /// elsewhere in the chat, its rows are the end's from this frame on.
    pub(crate) fn go_to_chat_end(
        &mut self,
        tx: &mut rune::Tx,
        pane: u64,
        subject: &str,
        viewport: &str,
    ) {
        if self.turn_to_chat_end(tx.window_key(), pane, subject) {
            self.draw_chat_lists();
            tx.scroll_to_bottom_instant(viewport.to_owned());
        } else {
            crate::panes::newest::go(tx, viewport.to_owned());
        }
    }

    /// Has pane `pane` stand in the part of its chat that reaches the chat's
    /// end, from the next pass on. Returns whether it stood in another part, whose
    /// lowest row isn't the chat's last.
    pub(super) fn turn_to_chat_end(&mut self, which: impl Which, pane: u64, subject: &str) -> bool {
        let window = self.windows.id_of(which);
        let away = self
            .chat_reader(window, pane, subject)
            .and_then(PaneChat::listed)
            .is_some_and(|listed| listed.draws.part != Part::End || listed.coming != Coming::No);
        if away {
            self.turn_chat_pane(window, pane, subject, Part::End);
        }
        self.release_chat_bottom(window, pane, subject);
        away
    }

    /// Has pane `pane` stand in this part of its chat from the next pass on.
    pub(crate) fn turn_chat_pane(
        &mut self,
        which: impl Which,
        pane: u64,
        subject: &str,
        part: Part,
    ) {
        self.note_in_chat_reader(which, pane, subject, |reader| {
            reader.turns_to(part);
            true
        });
    }

    pub(crate) fn release_chat_bottom(
        &mut self,
        which: impl Which,
        pane: u64,
        subject: &str,
    ) -> bool {
        let key = self.reader_key(which, pane, subject);
        let mut changed = false;
        ShownBy::apply_key(&mut self.windows.get_mut(which).pane_chats, &key, |store| {
            let Some(listed) = store.get_mut(&key).and_then(PaneChat::listed_mut) else {
                return false;
            };
            // While there is more to read, the blank space still belongs above the rows.
            changed = !listed.earlier && std::mem::take(&mut listed.bottom);
            changed
        });
        changed
    }

    #[cfg(feature = "tooling")]
    pub(crate) fn age_earlier_message_scene(&mut self, pane: u64, subject: &str) {
        self.note_in_chat_reader(self.windows.first_id(), pane, subject, |reader| {
            if let Some(listed) = reader.listed_mut() {
                listed.earlier_at = Instant::now().checked_sub(EARLIER_DELAY);
            }
            true
        });
        self.draw_chat_lists();
    }
}

/// Keeps the place of a pane on a chat. One that `came` into sight goes back to
/// where it was read, and `had` says that its place in the window had another chat
/// until now. Of any other the place is noted, in case it leaves: Rune forgets where
/// a list stood that it no longer draws. It makes no difference what took the chat
/// out of sight: another Fonso, another tab, another page, or a quick session over
/// the page.
pub(super) fn stand(
    reader: &mut PaneChat,
    key: &ReaderKey,
    viewport: String,
    (came, had): (bool, bool),
    window: WindowId,
    tx: &mut rune::Tx,
) {
    let rows = crate::chat::pane::rows_key(key.1);
    let born = reader.arrivals().0;
    let stands = &mut reader.stands;
    let place = stands.place.as_ref();
    match stands.moves.take() {
        Some(Moves::Row(row)) => {
            let at = place.map_or(0., |place| place.at);
            return tx.scroll_key_to(format!("{rows}/{row}"), at);
        }
        Some(Moves::End) => return tx.scroll_to_bottom_instant(viewport),
        None => {}
    }
    if came {
        if let Some(place) = place {
            tx.scroll_key_to(format!("{rows}/{}", place.row), place.at);
        } else if had {
            tx.scroll_to_bottom_instant(viewport);
        }
        return;
    }
    if stands.at_end {
        stands.place = None;
        return;
    }
    let key = key.clone();
    tx.read_anchor(rows, move |s: &mut App, anchor, tx| {
        // Nothing that is drawn reads the place, so it asks for no frame.
        tx.live_only();
        if let Some((row, at)) = anchor
            && s.windows.has(window)
        {
            s.note_chat_place(window, &key, born, (row, at));
        }
    });
}

impl App {
    /// The row `row` is at the top of the pane that `key` names, and its top stands
    /// `at` points below the pane's.
    fn note_chat_place(
        &mut self,
        window: WindowId,
        key: &ReaderKey,
        born: u64,
        (row, at): (String, f32),
    ) {
        let Some(stands) = self.reads_further_up(window, key, born) else {
            return;
        };
        // What a row shows is looked up once. From then on the pane follows it by
        // itself, as its rows are made.
        if let Some(place) = &mut stands.place
            && place.row == row
            && place.shows.is_some()
        {
            place.at = at;
            return;
        }
        let shows = self.shown_in_row(window, key, &row);
        if let Some(stands) = self.reads_further_up(window, key, born) {
            stands.place = Some(Place { row, at, shows });
        }
    }

    /// Where the pane that `key` names stands. None when that is the chat's end, and
    /// when its reader was made anew and has another number than `born`: what a frame
    /// said of the old one's rows doesn't hold for it.
    fn reads_further_up(
        &mut self,
        window: WindowId,
        key: &ReaderKey,
        born: u64,
    ) -> Option<&mut Stands> {
        let readers = ShownBy::quiet(&mut self.windows.get_mut(window).pane_chats);
        let reader = readers.get_mut(key)?;
        // Until its place is found, the pane has rows that nothing is known of.
        let listed = reader.listed();
        let is_there = listed.is_none_or(|listed| !matches!(listed.coming, Coming::Asks(_)));
        let is_same = reader.arrivals().0 == born;
        (is_same && is_there && !reader.stands.at_end).then_some(&mut reader.stands)
    }

    /// What the row `row` of the pane that `key` names shows of its chat.
    fn shown_in_row(&self, window: WindowId, key: &ReaderKey, row: &str) -> Option<Shows> {
        let parts = self.chat_parts(window, key.1, &key.2)?;
        let reader = ShownBy::peek(&self.windows.get(window).pane_chats).get(key)?;
        let held = self.data.held_chat_list(&reader.listed()?.draws.of.chat)?;
        reader.shows_in(row, &parts, held.held())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_keeps_its_number_until_it_says_nothing() {
        let mut screens = ChatScreens::default();
        let window = App::new().windows.first_id();
        let place = SpotPlace::Pane(1);
        let pane = Spot { window, place };
        let place = SpotPlace::Dialog(0);
        let dialog = Spot { window, place };
        let chat: Key = ("claude-code".into(), "one".into());

        let first = screens.reads(dialog, chat.clone(), Some("e7".into()), None, false);
        assert_ne!(first, screens.number(pane));
        screens.told(|shows, _, reads| {
            let between = Some(("e7".to_owned(), "e7".to_owned()));
            assert_eq!(shows.len(), 1);
            assert_eq!(shows[0].2.between, between, "it says where it goes");
            assert!(!shows[0].2.at_end);
            assert_eq!(reads, [(chat.clone(), Some("e7".to_owned()))]);
        });

        assert_eq!(
            screens.reads(dialog, chat.clone(), None, None, false),
            first
        );
        screens.told(|shows, _, _| {
            assert_eq!(shows[0].2.between, None);
            assert!(shows[0].2.at_end);
        });
        screens.told(|shows, _, reads| assert!(shows.is_empty() && reads.is_empty()));
        assert_ne!(screens.reads(dialog, chat, None, None, false), first);
    }
}
