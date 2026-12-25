//! Each window's readers of the chats its panes show: which chat a pane
//! reads, the level and width it is drawn at, and what the person opened in
//! it. Two panes on one chat, or two windows on one page, read it each at
//! its own place.
//!
//! A quick session's Chat pane has a reader like any other, kept under its
//! visit and the number the pane is drawn under rather than under a page.

use super::*;
use crate::chat::pane::Synced;
use crate::source::quick_sessions::area::{self, visit::Visit};

/// A quick session's Chat pane, as its reader is kept.
struct QuickPane {
    key: (String, u64),
    subject: String,
    detail: ResolvedDetail,
    /// What was open in it when the window last left it.
    folds: HashMap<String, crate::chat::pane::FoldChoice>,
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
        let key = self.pane_chat_key(which, pane);
        if let Some(reader) = ShownBy::of(&self.windows.get(which).pane_chats, &key)
            .get(&key)
            .filter(|reader| reader.subject == subject)
        {
            return Some(reader);
        }
        self.held_chat(subject).map(|chat| &**chat)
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
        let key = self.pane_chat_key(which, pane);
        let own = ShownBy::peek(&self.windows.get(which).pane_chats)
            .get(&key)
            .filter(|reader| reader.subject == subject.key());
        let held = || {
            let chat = ShownBy::peek(&self.chats).get(subject.key())?;
            Some(&**chat)
        };
        own.or_else(held)
    }

    pub(crate) fn edit_chat_reader(
        &mut self,
        which: impl Which,
        pane: u64,
        key: &str,
        edit: impl FnOnce(&mut PaneChat),
    ) {
        let pane_key = self.pane_chat_key(which, pane);
        if ShownBy::peek(&self.windows.get(which).pane_chats)
            .get(&pane_key)
            .is_some_and(|reader| reader.subject == key)
        {
            ShownBy::apply_key(
                &mut self.windows.get_mut(which).pane_chats,
                &pane_key,
                |store| {
                    edit(store.get_mut(&pane_key).unwrap());
                    true
                },
            );
        } else {
            ShownBy::apply_key(&mut self.chats, key, |store| {
                store.get_mut(key).is_some_and(|chat| {
                    edit(chat);
                    true
                })
            });
        }
    }

    pub(crate) fn pick_chat_ring(
        &mut self,
        which: impl Which,
        pane: u64,
        agent: &str,
        id: Option<String>,
    ) {
        let key = self.pane_chat_key(which, pane);
        // The ring writes only the bar's cell and the rows it leaves and enters.
        if let Some(reader) = ShownBy::quiet(&mut self.windows.get_mut(which).pane_chats)
            .get_mut(&key)
            .filter(|reader| reader.subject == agent)
        {
            reader.pick_ring(id);
        } else if id.is_some()
            && let Some(chat) = self.held_chat(agent)
        {
            // Even a chat pane that has not saved a detail setting owns its ring.
            let mut reader = PaneChat::for_pane(chat, agent);
            reader.pick_ring(id);
            ShownBy::apply_key(&mut self.windows.get_mut(which).pane_chats, &key, |store| {
                store.insert(key.clone(), reader);
                true
            });
        }
    }

    /// The chat panes the window `which` draws, each with its Alfonso and
    /// its detail setting.
    pub(super) fn shown_chat_panes(&self, which: impl Which) -> Vec<(u64, &str, Option<Detail>)> {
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
                .map_or(*self.opens_at, |chat| chat.level)
        } else {
            *self.opens_at
        }
    }

    /// Whether every chat pane on `agent` in any window shows no work, and
    /// some window shows one.
    pub(crate) fn all_chat_panes_show_no_work(&self, agent: &str) -> bool {
        let mut panes = self
            .windows
            .ids()
            .into_iter()
            .flat_map(|window| self.chat_panes_in_sight(window))
            .filter(|(_, subject, _)| *subject == agent)
            .peekable();
        panes.peek().is_some()
            && panes.all(|(_, _, detail)| {
                let level = detail
                    .unwrap_or_default()
                    .resolve(self.chat_default_for(agent))
                    .level;
                self.chat_levels.view(level).shows_no_work()
            })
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

    /// Whether a chat pane on `agent` in any window shows its thinking as
    /// it is written.
    pub(super) fn shows_live_thinking(&self, agent: &str) -> bool {
        self.windows
            .ids()
            .into_iter()
            .flat_map(|window| self.chat_panes_in_sight(window))
            .any(|(_, subject, detail)| {
                subject == agent
                    && self
                        .chat_levels
                        .view(
                            detail
                                .unwrap_or_default()
                                .resolve(self.chat_default_for(agent))
                                .level,
                        )
                        .kind(Kind::Thinking)
                        .show
            })
    }

    /// The Chat pane of the quick session the window `which` shows, with
    /// the key its reader is kept under and the chat's own subject.
    fn quick_chat_pane(&self, which: impl Which) -> Option<QuickPane> {
        let visit = area::visit(self, which)?;
        let pane = visit.chat_pane();
        let chat = &visit.shown.chat;
        Some(QuickPane {
            key: self.pane_chat_key(which, pane),
            subject: Subject::quick(chat).key().to_owned(),
            detail: ResolvedDetail {
                level: self.data.quick_sessions.chats.level_of(chat),
                width: visit.width,
            },
            folds: visit
                .kept(pane)
                .map(|kept| kept.folds.clone())
                .unwrap_or_default(),
        })
    }

    /// The key of the reader of each quick session's Chat pane a window
    /// shows, and the subject it reads.
    pub(super) fn quick_reader(&self, which: impl Which) -> Option<((String, u64), String)> {
        self.quick_chat_pane(which)
            .map(|pane| (pane.key, pane.subject))
    }

    /// Whether the Chat of the window `which`'s quick session wants the page
    /// before its first message, by where its rows were last drawn.
    pub(crate) fn quick_chat_near_top(&self, which: impl Which) -> bool {
        self.quick_reader(which)
            .and_then(|(key, _)| {
                ShownBy::peek(&self.windows.get(which).pane_chats)
                    .get(&key)
                    .map(PaneChat::wants_older)
            })
            .unwrap_or(false)
    }

    /// That page was asked for.
    pub(crate) fn quick_chat_asked_older(&mut self, which: impl Which) {
        self.edit_quick_paging(which, PaneChat::asked_older);
    }

    /// That page was let go of before it came.
    pub(crate) fn quick_chat_let_older_go(&mut self, which: impl Which) {
        self.edit_quick_paging(which, PaneChat::older_let_go);
    }

    /// Changes what the window `which`'s quick Chat remembers of the older
    /// pages it asked for, which nothing draws.
    fn edit_quick_paging(&mut self, which: impl Which, edit: fn(&mut PaneChat)) {
        let Some((key, _)) = self.quick_reader(which) else {
            return;
        };
        let readers = &mut self.windows.get_mut(which).pane_chats;
        if let Some(reader) = ShownBy::quiet(readers).get_mut(&key) {
            edit(reader);
        }
    }

    /// Keeps the reader of every window's quick session to the chat's rows
    /// and to the level and width it is shown at.
    pub(crate) fn sync_quick_panes(&mut self) -> bool {
        self.windows
            .ids()
            .into_iter()
            .fold(false, |changed, window| {
                self.sync_quick_pane(window) | changed
            })
    }

    fn sync_quick_pane(&mut self, which: impl Which) -> bool {
        let Some(QuickPane {
            key,
            subject,
            detail,
            folds,
        }) = self.quick_chat_pane(which)
        else {
            return false;
        };
        if let Some(chat) = ShownBy::quiet(&mut self.chats).get_mut(&subject) {
            chat.sync_quick_ring_controls();
        }
        let chat = ShownBy::peek(&self.chats).get(&subject);
        let values = Shown::peek(&self.chat_levels).view(detail.level);
        let mut changed = false;
        ShownBy::apply_key(&mut self.windows.get_mut(which).pane_chats, &key, |store| {
            let made = !store.contains_key(&key);
            let reader = store.entry(key.clone()).or_insert_with(|| {
                let mut reader = PaneChat::new(subject, detail, values.clone());
                reader.restore_folds(&folds);
                reader
            });
            let synced = match chat {
                Some(chat) => reader.sync(chat, detail, values),
                None => {
                    let pane = reader.set_detail(detail, values);
                    Synced { pane, any: pane }
                }
            };
            changed = synced.any || made;
            synced.pane || made
        });
        changed
    }

    /// Takes what the person opened and shut in the Chat pane of `left`, a
    /// visit the window `which` is leaving, into the visit, for Back. The
    /// chat's rows stay with the chat.
    pub(crate) fn keep_quick_folds(&mut self, which: impl Which, left: &mut Visit) {
        let pane = left.chat_pane();
        let key = (left.readers_key(), pane);
        if let Some(reader) = ShownBy::peek(&self.windows.get(which).pane_chats).get(&key) {
            let folds = reader.fold_choices();
            left.keep(pane, |kept| kept.folds = folds);
        }
    }

    pub(crate) fn sync_chat_panes(&mut self, which: impl Which) -> bool {
        self.sync_page_chat_panes(which) | self.sync_quick_pane(which)
    }

    /// Lets what arrived in the chats on screen glide in at their ends. Rune
    /// otherwise lands a change nobody pressed for within one frame, and the
    /// words the person is reading hop with every new line. A chat only just
    /// put on screen lands whole, and so does one read further up.
    pub(super) fn glide_arrivals(&mut self, which: impl Which, tx: &mut rune::Tx) {
        #[cfg(test)]
        if !crate::chat::pane::ARRIVALS_GLIDE.get() {
            return;
        }
        let quick = self.quick_reader(which);
        let quick = quick
            .iter()
            .map(|((_, pane), subject)| (*pane, subject.as_str()));
        let panes: Vec<_> = self
            .shown_chat_panes(which)
            .into_iter()
            .map(|(pane, agent, _)| (pane, agent))
            .chain(quick)
            .filter_map(|(pane, subject)| {
                let own = ShownBy::peek(&self.windows.get(which).pane_chats)
                    .get(&self.pane_chat_key(which, pane))
                    .filter(|reader| reader.subject == subject);
                let held = || ShownBy::peek(&self.chats).get(subject).map(|chat| &**chat);
                Some((pane, own.or_else(held)?.arrivals()))
            })
            .collect();
        let before = std::mem::replace(
            &mut self.windows.get_mut(which).chat_arrivals,
            panes.iter().copied().collect(),
        );
        let gliding: HashSet<u64> = panes
            .into_iter()
            .filter(|(pane, now)| {
                before
                    .get(pane)
                    .is_some_and(|then| then.0 == now.0 && then.1 < now.1)
            })
            .map(|(pane, _)| pane)
            .collect();
        for pane in &gliding {
            tx.grow_visible_tail(crate::chat::pane::rows_key(*pane));
        }
        self.windows.get_mut(which).chat_gliding = gliding;
    }

    fn sync_page_chat_panes(&mut self, which: impl Which) -> bool {
        let page = self.view_of(which).id.clone();
        let shown: Vec<_> = self
            .shown_chat_panes(which)
            .into_iter()
            .map(|(pane, agent, detail)| {
                (
                    (page.clone(), pane),
                    agent.to_owned(),
                    detail,
                    detail
                        .unwrap_or_default()
                        .resolve(self.chat_default_for(agent)),
                    self.agent(agent).is_some(),
                    (!self.windows.get(which).chat_folds.is_empty())
                        .then(|| self.data.chat_of(agent))
                        .flatten(),
                )
            })
            .collect();
        let mut changed = false;
        // The held reader also serves panes that have not chosen a detail level.
        // Its stop catalog is used by key handlers, not by any draw.
        let held = ShownBy::quiet(&mut self.chats);
        for (_, agent, _, _, has_alfonso, _) in &shown {
            if let Some(chat) = held.get_mut(agent) {
                chat.sync_ring_controls(*has_alfonso, &self.data.ask_calls);
            }
        }
        // Peeking is deliberate: the readers have separate dependencies and
        // the held chats are implementation inputs for this bookkeeping.
        let chats = ShownBy::peek(&self.chats);
        let levels = Shown::peek(&self.chat_levels);
        let window = self.windows.get_mut(which);
        let fold_memory = &window.chat_folds;
        ShownBy::apply(&mut window.pane_chats, |store| {
            let mut written = Vec::new();
            let mut words = false;
            for (key, agent, saved, detail, _, session) in shown {
                let folds = session.and_then(|session| fold_memory.get(&(key.clone(), session)));
                if saved.is_none()
                    && folds.is_none()
                    && !store
                        .get(&key)
                        .is_some_and(|reader| reader.subject == agent)
                    && chats.get(&agent).is_some_and(|chat| {
                        chat.level == detail.level
                            && chat.width == detail.width
                            && chat.matches_view(&levels.view(detail.level))
                    })
                {
                    continue;
                }
                let values = levels.view(detail.level);
                let reader = store.entry(key.clone()).or_insert_with(|| {
                    written.push(key.clone());
                    let mut reader = PaneChat::new(agent.clone(), detail, values.clone());
                    if let Some(folds) = folds {
                        reader.restore_folds(folds);
                    }
                    if let Some(chat) = chats.get(&agent) {
                        reader.copy_read_position(chat);
                    }
                    reader
                });
                if reader.subject != agent {
                    *reader = PaneChat::new(agent, detail, values.clone());
                    if let Some(folds) = folds {
                        reader.restore_folds(folds);
                    }
                    written.push(key.clone());
                }
                if let Some(chat) = chats.get(&reader.subject) {
                    let synced = reader.sync(chat, detail, values);
                    words |= synced.any;
                    if synced.pane && written.last() != Some(&key) {
                        written.push(key);
                    }
                } else if reader.set_detail(detail, values) && written.last() != Some(&key) {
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
                level: reader.level,
                width: reader.width,
            })
            .unwrap_or_else(|| ResolvedDetail {
                level: self.chat_default_for(agent),
                ..ResolvedDetail::default()
            })
    }
}
