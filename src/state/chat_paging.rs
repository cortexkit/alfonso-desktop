//! Read older pages on demand, sharing one cursor across all visible readers.

use super::*;

impl App {
    /// Reads the page before chat `key`'s first held message, for a step
    /// log scrolled near its top.
    pub(crate) fn read_older_steps(&mut self, key: &Key) {
        #[cfg(test)]
        if let Some(calls) = &mut self.data.step_pages {
            if self.data.transcripts.older_request(key).is_some() {
                calls.push(key.clone());
                self.data.transcripts.begin_older(key);
            }
            return;
        }
        if let Some(live) = &*self.live {
            live.read_older(&mut self.data, key, false);
        }
    }

    /// Follows only step logs in sight, including those in transcript dialogs.
    pub(super) fn read_step_pages(
        &mut self,
        homes: &[(u64, views::Component, Key)],
        sides: &[(
            alfonso_core::panes::work_side::SideTab,
            alfonso_core::panes::work_side::Worker,
        )],
    ) {
        use alfonso_core::panes::work_side::SideTab;
        for (pane, component, key) in homes {
            if *component == views::Component::StepLog && self.step_log_near_top(*pane, key) {
                self.read_older_steps(key);
            }
        }
        for (tab, worker) in sides {
            if *tab == SideTab::Steps
                && self.step_log_near_top(crate::dialog::work::PANE, &worker.key)
            {
                self.read_older_steps(&worker.key);
            }
        }
        for window in self.windows.ids() {
            let Some(key) = crate::dialog::run_transcript::steps_in_sight(self, window) else {
                continue;
            };
            if self.step_log_near_top(crate::dialog::run_transcript::PANE, &key) {
                self.read_older_steps(&key);
            }
        }
    }

    /// Reads the newest Simple page without waiting for the full transcript. The
    /// session details must confirm the message tool before asking for it.
    fn read_simple_newest(&mut self, subject: &Subject, key: &Key) -> bool {
        if subject.read_only()
            || !self.data.attachment_details.says(key)
            || !self.all_chat_panes_show_no_work(subject.key())
        {
            return false;
        }
        let Some(asked) = self.data.transcripts.simple_newest_request(key) else {
            return false;
        };
        #[cfg(test)]
        if self.replay_simple_read(key, &asked) {
            return true;
        }
        self.live
            .as_ref()
            .is_some_and(|live| live.read_simple(&mut self.data, key, asked))
    }

    /// Whether a window shows step log `pane` of chat `key` near its top.
    /// Each window keeps where its own log is scrolled, so any window that
    /// has it near the top asks for the older page, unless the log is on a
    /// page a quick session covers.
    fn step_log_near_top(&self, pane: u64, key: &Key) -> bool {
        self.data.transcripts.of(key).is_some_and(|chat| {
            self.windows.ids().into_iter().any(|id| {
                let window = self.windows.get(id);
                let hidden = self.covered(id) && window.view.root.find(pane).is_some();
                !hidden
                    && !window.chat_retention.trimmed(key, chat)
                    && window.panes.step_log.near_top(pane, key, chat)
            })
        })
    }

    /// Reads history from before this subject's first message, where the
    /// chat wants it or holds no message at all.
    pub(super) fn read_older(&mut self, subject: &Subject, key: &Key) {
        // A notice's search reads these pages itself, unless a quick session
        // covers its page and it waits.
        if self.windows.ids().into_iter().any(|window| {
            !self.covered(window)
                && self
                    .windows
                    .get(window)
                    .said_reveal
                    .as_ref()
                    .is_some_and(|reveal| reveal.searching(key))
        }) {
            return;
        }
        if self.read_simple_newest(subject, key) {
            return;
        }
        let chat_key = subject.key();
        let chat = self.chats.get(chat_key);
        // At a level that shows none of the work, an Alfonso that speaks
        // with `say` has its older conversation read from Occipital's
        // Simple view. Reads of it that find nothing to show don't stop
        // the chat asking, as they stop it asking for older pages.
        let conversation = !subject.read_only()
            && chat.is_some_and(Chat::says)
            && self.all_chat_panes_show_no_work(chat_key);
        let Some(transcript) = self.data.transcripts.of(key) else {
            return;
        };
        let seeded = transcript.simple.seeded;
        // Every window's readers of the chat: one read serves them all.
        let panes: Vec<_> = self
            .windows
            .ids()
            .into_iter()
            .filter(|window| {
                !self
                    .windows
                    .get(*window)
                    .chat_retention
                    .trimmed(key, transcript)
            })
            .flat_map(|window| {
                self.chat_panes_in_sight(window)
                    .into_iter()
                    .filter(|(_, agent, _)| *agent == chat_key)
                    .map(|(pane, _, _)| pane)
                    .filter(|pane| {
                        self.chat_of(window, *pane, subject).is_some_and(|chat| {
                            if conversation {
                                chat.wants_simple()
                                    && (!seeded
                                        || chat.all_rows_in_sight()
                                        || self
                                            .windows
                                            .get(window)
                                            .chat_ring_positions
                                            .at_end(&subject.viewport(*pane))
                                            .offered())
                            } else {
                                chat.wants_older()
                            }
                        })
                    })
                    .map(|pane| (window, self.pane_chat_key(window, pane)))
                    .collect::<Vec<_>>()
            })
            .collect();
        // A chat can hold no message at all and still have history: when
        // its session was moved to another of the programs that host
        // sessions, the new host keeps only what came after the move. With
        // no list to reach the top of, that history is read at once.
        let empty = transcript.wants_older();
        let wanted = !panes.is_empty()
            || (subject.read_only()
                && chat.is_some_and(|chat| chat.wants_older())
                && !self
                    .windows
                    .iter()
                    .any(|w| w.chat_retention.trimmed(key, transcript)));
        if !(wanted || empty) {
            return;
        }
        if self.read_older_page(key, conversation) {
            for (window, pane) in panes {
                if let Some(reader) =
                    ShownBy::quiet(&mut self.windows.get_mut(window).pane_chats).get_mut(&pane)
                {
                    if conversation {
                        reader.asked_simple();
                    } else {
                        reader.asked_older();
                    }
                }
            }
            if subject.read_only()
                && let Some(chat) = ShownBy::quiet(&mut self.chats).get_mut(chat_key)
            {
                chat.asked_older();
            }
        }
    }

    /// Starts a page the reader has asked for, using the transcript's shared cursor.
    pub(crate) fn read_older_page(&mut self, key: &Key, conversation: bool) -> bool {
        #[cfg(test)]
        if self.replay_older_read(key, conversation) {
            return true;
        }
        self.live
            .as_ref()
            .is_some_and(|live| live.read_older(&mut self.data, key, conversation))
    }
}
