use super::*;
use crate::chat::pane::FoldChoice;
use crate::{
    dialog::Dialog,
    panes::{run_chart, step_log},
};
use alfonso_core::panes::work_side::SideTab;

const AT_END_FOR: Duration = Duration::from_secs(60);

struct Reader {
    scope: String,
    pane: u64,
    subject: Option<String>,
}

impl Reader {
    fn chat(pane: u64, subject: &Subject) -> Self {
        Self {
            scope: subject.viewport(pane),
            pane,
            subject: Some(subject.key().to_owned()),
        }
    }

    fn log(pane: u64, key: &Key) -> Self {
        Self {
            scope: step_log::viewport(pane, key),
            pane,
            subject: None,
        }
    }

    fn shows_none_of(
        &self,
        app: &App,
        window: WindowId,
        key: &Key,
        chat: &Transcript,
        dropped: &HashSet<&str>,
    ) -> bool {
        if let Some(subject) = &self.subject {
            app.chat_reader(window, self.pane, subject)
                .is_some_and(|reader| reader.shows_none_of(dropped))
        } else {
            app.windows
                .get(window)
                .panes
                .step_log
                .shows_none_of(self.pane, key, chat, dropped)
        }
    }
}

#[derive(Default)]
pub(super) struct Readers {
    page: String,
    positions: HashMap<String, Option<Instant>>,
    routes: HashMap<String, Key>,
    settled: HashMap<Key, Rest>,
    /// The page a quick session covers, and the chat each of its Chat panes
    /// goes back to, by viewport, where the pane was away from its chat's
    /// end. Held until the page's own poll follows the chat again.
    covered: Option<(String, HashMap<String, Key>)>,
    #[cfg(test)]
    pub(super) test_now: Option<Instant>,
    #[cfg(test)]
    pub(super) older_reads: Vec<alfonso_core::wire::transcript::OlderRequest>,
    #[cfg(test)]
    pub(super) simple_reads: Vec<(Key, alfonso_core::wire::transcript::SimpleRequest)>,
}

struct Rest {
    scopes: Vec<String>,
    since: Instant,
    // Trimming can put the first row back in view without anyone scrolling.
    // Don't prefetch the pages just discarded. Replacing the history changes
    // the paging generation or cut number even if the row count stays the same.
    cut: Option<(u64, u64)>,
}

impl Readers {
    pub(super) fn trimmed(&self, key: &Key, chat: &Transcript) -> bool {
        self.settled.get(key).and_then(|rest| rest.cut) == Some(chat.paging_epoch())
    }

    /// Whether the reader in viewport `scope` is away from its chat's end, or
    /// hasn't said yet that it rests there.
    fn away(&self, scope: &str) -> bool {
        self.positions.get(scope).is_none_or(Option::is_none)
    }

    /// Notes the chats the covered page `page` goes back to: `shown` is each
    /// of its Chat panes that still has a held chat, by viewport. A pane's
    /// reader counts once, as the last poll before the session opened left
    /// it. Once its pane or its chat changes it is let go for good, since
    /// what is read for it afterwards is another copy.
    pub(super) fn keep_covered(&mut self, page: String, shown: Vec<(String, Key)>) {
        let before = self
            .covered
            .take()
            .filter(|(held, _)| *held == page)
            .map_or_else(HashMap::new, |(_, chats)| chats);
        let here = self.page == page;
        let mut kept = HashMap::new();
        for (scope, key) in shown {
            let route = self.routes.remove(&scope);
            let left_away = here && route.as_ref() == Some(&key) && self.away(&scope);
            if left_away || before.get(&scope) == Some(&key) {
                kept.insert(scope, key);
            }
        }
        if !kept.is_empty() {
            self.covered = Some((page, kept));
        }
    }

    /// The chats noted by [`Self::keep_covered`].
    pub(super) fn covered_chats(&self) -> impl Iterator<Item = &Key> {
        self.covered.iter().flat_map(|(_, chats)| chats.values())
    }
}

pub(super) type Folds = HashMap<((String, u64), Key), HashMap<String, FoldChoice>>;

impl App {
    #[cfg(test)]
    pub(crate) fn has_remembered_fold(&self, pane: u64, key: &Key, id: &str) -> bool {
        let first = self.windows.first_id();
        self.windows
            .first()
            .chat_folds
            .get(&(self.pane_chat_key(first, pane), key.clone()))
            .is_some_and(|folds| folds.contains_key(id))
    }

    pub(super) fn remembers_chat_folds(&self) -> bool {
        #[cfg(test)]
        if self
            .windows
            .first_window()
            .chat_retention
            .test_now
            .is_some()
        {
            return true;
        }
        self.live.is_some()
    }

    /// Keeps the fold a reader in the window `which` chose, so the reader
    /// shows it again once it is made again.
    pub(super) fn remember_fold(&mut self, which: impl Which, pane: u64, subject: &str, id: &str) {
        if !self.remembers_chat_folds() {
            return;
        }
        let Some(session) = self.data.chat_of(subject) else {
            return;
        };
        let choice = self
            .chat_reader(which, pane, subject)
            .and_then(|reader| reader.fold_choice(id));
        let key = (self.pane_chat_key(which, pane), session);
        if let Some(choice) = choice {
            self.windows
                .get_mut(which)
                .chat_folds
                .entry(key)
                .or_default()
                .insert(id.to_owned(), choice);
        } else if let Some(record) = self.windows.get_mut(which).chat_folds.get_mut(&key) {
            record.remove(id);
        }
    }

    pub(super) fn prune_chat_folds(&mut self, key: &Key) {
        let chat = self.data.transcripts.of(key);
        let step_held = |id: &str| {
            chat.is_some_and(|chat| chat.messages.iter().any(|row| row.message_id == id))
        };
        // Each window keeps its own picks; none stays on a dropped step.
        for window in self.windows.iter_mut() {
            Shown::quiet(&mut window.panes.step_log).retain_steps(key, step_held);
        }
        for window in self.windows.iter_mut() {
            window.chat_folds.retain(|(_, session), record| {
                if session == key {
                    record.retain(|_, fold| {
                        chat.is_some_and(|chat| {
                            chat.messages
                                .iter()
                                .chain(&chat.simple.messages)
                                .any(|row| row.message_id == fold.message)
                        })
                    });
                }
                !record.is_empty()
            });
        }
    }

    /// Drops the chats no window shows any longer, and each window's readers
    /// of panes it no longer shows. `shown` is what every window's dialogs
    /// show.
    pub(super) fn drop_unshown_chats(&mut self, shown: &[(Subject, Key)]) -> bool {
        let panes: Vec<(WindowId, HashMap<_, _>)> = self
            .windows
            .ids()
            .into_iter()
            .map(|window| {
                let panes = self
                    .shown_chat_panes(window)
                    .into_iter()
                    .map(|(pane, agent, _)| (self.pane_chat_key(window, pane), agent.to_owned()))
                    .chain(self.quick_reader(window))
                    .collect();
                (window, panes)
            })
            .collect();
        let modal: Vec<_> = self
            .windows
            .ids()
            .into_iter()
            .filter_map(|window| self.modal_transcript(window))
            .collect();
        // A quick session has a reader here but no ordinary transcript key.
        let quick = self.quick_chats_in_sight();
        let gone: Vec<_> = ShownBy::peek(&self.chats)
            .keys()
            .filter(|id| {
                !shown
                    .iter()
                    .any(|(subject, _)| subject.key() == id.as_str())
                    && !quick
                        .iter()
                        .any(|(subject, _)| subject.key() == id.as_str())
                    && !panes
                        .iter()
                        .any(|(_, panes)| panes.values().any(|agent| agent == *id))
                    && !modal
                        .iter()
                        .any(|key| self.data.chat_of(id).as_ref() == Some(key))
            })
            .cloned()
            .collect();
        for id in &gone {
            ShownBy::quiet(&mut self.chats).remove(id);
            ShownBy::forget(&mut self.chats, id);
        }
        let mut dropped = false;
        for (window, panes) in panes {
            let unshown: Vec<_> = ShownBy::peek(&self.windows.get(window).pane_chats)
                .iter()
                .filter(|(pane, reader)| panes.get(*pane) != Some(&reader.subject))
                .map(|(pane, _)| pane.clone())
                .collect();
            let readers = &mut self.windows.get_mut(window).pane_chats;
            for pane in &unshown {
                ShownBy::quiet(readers).remove(pane);
                ShownBy::forget(readers, pane);
            }
            dropped |= !unshown.is_empty();
        }
        !gone.is_empty() || dropped
    }

    #[cfg(test)]
    pub(crate) fn set_retention_clock(&mut self, now: Instant) {
        self.set_retention_clock_in(self.windows.first_id(), now);
    }

    /// The same for the window `which`, which keeps its own clock.
    #[cfg(test)]
    pub(crate) fn set_retention_clock_in(&mut self, which: impl Which, now: Instant) {
        self.windows.get_mut(which).chat_retention.test_now = Some(now);
    }

    #[cfg(test)]
    pub(crate) fn pop_retention_read(
        &mut self,
    ) -> Option<alfonso_core::wire::transcript::OlderRequest> {
        self.windows.first_mut().chat_retention.older_reads.pop()
    }

    /// The oldest read of a chat's Simple history that a window test has
    /// not answered yet ([`Self::replay_older_read`]).
    #[cfg(test)]
    pub(crate) fn take_simple_read(
        &mut self,
    ) -> Option<(Key, alfonso_core::wire::transcript::SimpleRequest)> {
        let reads = &mut self.windows.first_mut().chat_retention.simple_reads;
        (!reads.is_empty()).then(|| reads.remove(0))
    }

    /// Stands in for the connection's read of a chat's older history in a
    /// window test that set a retention clock, which has no connection:
    /// keeps the request the connected window would send, older pages or
    /// with `simple` the Simple history, and marks it as out for the test
    /// to answer. False when nothing would be sent. The test's clock and
    /// the reads it answers are the first window's.
    #[cfg(test)]
    pub(super) fn replay_older_read(&mut self, key: &Key, simple: bool) -> bool {
        if self.windows.first().chat_retention.test_now.is_none() {
            return false;
        }
        if simple {
            return self
                .data
                .transcripts
                .simple_request(key)
                .is_some_and(|asked| self.replay_simple_read(key, &asked));
        } else {
            let Some(asked) = self.data.transcripts.older_request(key) else {
                return false;
            };
            self.windows
                .first_mut()
                .chat_retention
                .older_reads
                .push(asked);
            self.data
                .update_transcript(key, |held| held.begin_older(key));
        }
        true
    }

    #[cfg(test)]
    pub(super) fn replay_simple_read(
        &mut self,
        key: &Key,
        asked: &alfonso_core::wire::transcript::SimpleRequest,
    ) -> bool {
        let retention = &mut self.windows.first_mut().chat_retention;
        if retention.test_now.is_none() {
            return false;
        }
        retention.simple_reads.push((key.clone(), asked.clone()));
        self.data
            .update_transcript(key, |held| held.begin_simple(key));
        true
    }

    #[cfg(test)]
    pub(crate) fn retention_position(&self, scope: &str) -> Option<bool> {
        self.windows
            .first()
            .chat_retention
            .positions
            .get(scope)
            .map(Option::is_some)
    }

    /// Notes whether a reader in the window `which` rests at its chat's end.
    pub(crate) fn note_chat_position(
        &mut self,
        which: impl Which,
        page: &str,
        scope: &str,
        at_end: bool,
    ) {
        let readers = &mut self.windows.get_mut(which).chat_retention;
        if readers.page != page || readers.positions.get(scope).map(Option::is_some) == Some(at_end)
        {
            return;
        }
        let now = Instant::now();
        #[cfg(test)]
        let now = readers.test_now.unwrap_or(now);
        readers
            .positions
            .insert(scope.into(), at_end.then_some(now));
        // Even if two scroll events arrive before poll, a trip away from the
        // end starts the quiet period over.
        if !at_end {
            readers
                .settled
                .retain(|_, rest| !rest.scopes.iter().any(|name| name == scope));
        }
        self.wake_for_poll();
    }

    /// Even a pane that fits on one screen can receive a wheel or Page Up.
    /// Give that request a fresh quiet period in every window sharing the
    /// cursor, so a second window can't cut the page before it is drawn.
    pub(crate) fn resume_history(&mut self, which: impl Which, scope: &str) {
        let Some(key) = self
            .windows
            .get(which)
            .chat_retention
            .routes
            .get(scope)
            .cloned()
        else {
            return;
        };
        let now = Instant::now();
        let mut resumed = false;
        for window in self.windows.iter_mut() {
            let readers = &mut window.chat_retention;
            #[cfg(test)]
            let now = readers.test_now.unwrap_or(now);
            if let Some(rest) = readers.settled.get_mut(&key) {
                rest.since = now;
                resumed |= rest.cut.take().is_some();
            }
        }
        if resumed {
            self.wake_for_poll();
        }
    }

    /// The transcript a dialog in the window `which` shows over its page.
    pub(crate) fn modal_transcript(&self, which: impl Which) -> Option<Key> {
        match self.windows.get(which).dialog.as_ref()? {
            Dialog::Call(opened) => opened.chat.clone(),
            // One of a quick session holds no chat the app reads by its
            // harness and session, even where one has the same pair.
            Dialog::ContextPart(opened) if opened.at().is_none() => {
                let session = opened.session();
                Some((session.harness.clone(), session.session.clone()))
            }
            _ => None,
        }
    }

    /// Cuts a long transcript down once every reader of it, in the window
    /// `which` and in every other, has rested at its end for a while.
    /// `shown` is what the window's dialogs show.
    pub(super) fn poll_chat_retention(
        &mut self,
        which: impl Which,
        shown: &[(Subject, Key)],
    ) -> Option<Duration> {
        let window = self.windows.id_of(which);
        let now = Instant::now();
        #[cfg(test)]
        let now = self
            .windows
            .get(window)
            .chat_retention
            .test_now
            .unwrap_or(now);
        let page = &self.view_of(window).id;
        let mut scopes: HashMap<Key, Vec<Reader>> = HashMap::new();
        let mut blocked: HashSet<_> = self.modal_transcript(window).into_iter().collect();
        // A chat can still be at its newest while a notice searches older pages.
        blocked.extend(
            self.windows
                .iter()
                .filter_map(|window| window.said_reveal.as_ref()?.searching_key().cloned()),
        );
        for (pane, component) in self.panes_in_sight(window) {
            if component.is_chat()
                && let Some((_, agent)) = self.view_of(window).root.pane_subject(pane)
                && let Some(key) = self.data.chat_of(agent)
            {
                scopes
                    .entry(key)
                    .or_default()
                    .push(Reader::chat(pane, &Subject::Alfonso(agent.into())));
            }
        }
        for (pane, component, key) in self.shown_home_chats(window) {
            if component == views::Component::StepLog {
                scopes
                    .entry(key.clone())
                    .or_default()
                    .push(Reader::log(pane, &key));
            } else {
                // The map's selection is not a scroll position in the transcript.
                blocked.insert(key);
            }
        }
        for (subject, key) in shown {
            let pane = match subject {
                Subject::Step { .. } => run_chart::READER_PANE,
                Subject::Work { .. } => crate::dialog::work::PANE,
                _ => continue,
            };
            if scopes.contains_key(key) {
                // A dialog over another reader of this same transcript can
                // cover rows whose position is not apparent from the dialog.
                blocked.insert(key.clone());
            }
            scopes
                .entry(key.clone())
                .or_default()
                .push(Reader::chat(pane, subject));
        }
        if let Some((tab, worker)) = crate::dialog::work::side_in_sight(self, window) {
            if tab == SideTab::Steps {
                scopes
                    .entry(worker.key.clone())
                    .or_default()
                    .push(Reader::log(crate::dialog::work::PANE, &worker.key));
            } else {
                blocked.insert(worker.key);
            }
        }
        // A step can still show an older message while the pane below it is
        // resting at the newest one.
        blocked.extend(crate::dialog::step::held_chats(self, window).cloned());
        // Another window whose reader of a transcript is away from its end
        // still shows rows a cut would take, and a reader that was away from
        // its end when a quick session covered its page goes back to them.
        for other in self.windows.ids() {
            let readers = &self.windows.get(other).chat_retention;
            blocked.extend(readers.covered_chats().cloned());
            if other != window {
                blocked.extend(
                    readers
                        .routes
                        .iter()
                        .filter(|(scope, _)| readers.away(scope))
                        .map(|(_, key)| key.clone()),
                );
            }
        }
        let covered = self.covered(window);
        if self.windows.get(window).chat_retention.page != *page {
            self.windows.get_mut(window).chat_retention = Readers {
                page: page.clone(),
                #[cfg(test)]
                test_now: self.windows.get(window).chat_retention.test_now,
                ..Readers::default()
            };
        }
        let readers = &mut self.windows.get_mut(window).chat_retention;
        let routes = scopes
            .iter()
            .flat_map(|(key, readers)| {
                readers
                    .iter()
                    .map(move |reader| (reader.scope.clone(), key.clone()))
            })
            .collect::<HashMap<_, _>>();
        for (scope, key) in &routes {
            if readers
                .routes
                .get(scope)
                .is_some_and(|before| before != key)
                && let Some(Some(since)) = readers.positions.get_mut(scope)
            {
                // The same viewport can start showing another Alfonso.
                // Time spent at its old end does not count for the new chat.
                *since = now;
            }
        }
        readers.routes = routes;
        // The page shows again. Its readers count as any window's do from
        // here on, once the chats they show are followed again.
        if !covered && let Some((_, chats)) = &mut readers.covered {
            let transcripts = &self.data.transcripts;
            chats.retain(|scope, key| {
                readers.routes.get(scope) == Some(key) && !transcripts.followed(key)
            });
            if chats.is_empty() {
                readers.covered = None;
            }
        }
        readers.positions.retain(|scope, _| {
            scopes
                .values()
                .flatten()
                .any(|reader| &reader.scope == scope)
        });
        readers.settled.retain(|key, _| scopes.contains_key(key));
        let mut due = None;
        let mut cuts = Vec::new();
        for (key, visible) in scopes {
            if visible.iter().any(|reader| {
                readers
                    .positions
                    .get(&reader.scope)
                    .and_then(|at| *at)
                    .is_none()
            }) {
                readers.settled.remove(&key);
                continue;
            }
            let mut names: Vec<_> = visible.iter().map(|reader| reader.scope.clone()).collect();
            names.sort_unstable();
            let since = visible
                .iter()
                .filter_map(|reader| readers.positions.get(&reader.scope).copied().flatten())
                .max()
                .unwrap_or(now);
            let measured = readers.settled.entry(key.clone()).or_insert_with(|| Rest {
                scopes: names.clone(),
                since,
                cut: None,
            });
            if measured.scopes != names {
                *measured = Rest {
                    scopes: names,
                    since: now,
                    cut: None,
                };
            }
            if blocked.contains(&key) || !self.data.transcripts.needs_cut(&key) {
                continue;
            }
            let at = measured.since + AT_END_FOR;
            if at <= now {
                cuts.push((key, visible));
            } else {
                due = Some(due.map_or(at, |before: Instant| at.min(before)));
            }
        }
        for (key, readers) in cuts {
            let Some(chat) = self.data.transcripts.of(&key) else {
                continue;
            };
            let dropped: HashSet<_> = chat
                .rows_to_cut()
                .map(|row| row.message_id.as_str())
                .collect();
            if !dropped.is_empty()
                && readers
                    .iter()
                    .all(|reader| reader.shows_none_of(self, window, &key, chat, &dropped))
                && self
                    .data
                    .update_transcript(&key, |held| held.cut_if_large(&key))
            {
                let epoch = self.data.transcripts.of(&key).unwrap().paging_epoch();
                for window in self.windows.iter_mut() {
                    if let Some(rest) = window.chat_retention.settled.get_mut(&key) {
                        rest.cut = Some(epoch);
                    }
                }
                self.data.prune_chat_rows(&key);
                self.prune_chat_folds(&key);
            }
        }
        due.map(|at| at.saturating_duration_since(now))
    }
}
