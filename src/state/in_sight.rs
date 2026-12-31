//! What a window shows that the poll reads and watches for: the chats,
//! run and chart transcripts, rooms, readers, artifacts and Magic Context
//! panes in sight on the page it shows. The poll reads for every open
//! window at once: each `*_in_sight` helper is the union of what the
//! windows show, worked out from each window's own stored state, with
//! every item once. Whichever window's frame runs the poll, the same reads
//! are wanted, so frames that alternate between windows start and stop
//! nothing; a read ends only once no window shows what it reads.

use super::*;
use alfonso_core::panes::quick_sessions::RowKey;
use alfonso_core::wire::quick_chat::QuickChatKey;

/// Adds to `into` each of `items` it doesn't hold yet, in the order they
/// come.
pub(crate) fn add_new<T: PartialEq>(into: &mut Vec<T>, items: impl IntoIterator<Item = T>) {
    for item in items {
        if !into.contains(&item) {
            into.push(item);
        }
    }
}

impl App {
    /// What `sight` gives for each open window, each item once, in the
    /// order the windows were opened.
    pub(crate) fn in_sight<T: PartialEq, I: IntoIterator<Item = T>>(
        &self,
        sight: impl Fn(WindowId) -> I,
    ) -> Vec<T> {
        let mut union = Vec::new();
        for window in self.windows.ids() {
            add_new(&mut union, sight(window));
        }
        union
    }

    /// The panes of its page the person can see in the window `which`: those
    /// it draws, or none while a quick session covers the page. What starts a
    /// read asks this. What closes or forgets a pane's own things once the
    /// pane has gone asks [`Self::shown_panes`]: a covered page still has its
    /// panes, and Back shows them as they were.
    pub(crate) fn panes_in_sight(&self, which: impl Which) -> Vec<(u64, views::Component)> {
        if self.covered(which) {
            return Vec::new();
        }
        self.shown_panes(which)
    }

    /// Chat panes that draw a Fonso, not just a group with its id still saved.
    /// A pane left open after retirement draws no chat, even if its reader
    /// still holds the old session. A quick session can also cover the page.
    pub(super) fn chat_panes_in_sight(
        &self,
        which: impl Which,
    ) -> Vec<(u64, &str, Option<Detail>)> {
        if self.covered(which) {
            return Vec::new();
        }
        let mut panes = self.shown_chat_panes(which);
        panes.retain(|(_, agent, _)| self.agent(agent).is_some());
        panes
    }

    /// [`Self::in_sight`] over the windows whose page is in sight.
    pub(super) fn on_pages_in_sight<T: PartialEq, I: IntoIterator<Item = T>>(
        &self,
        sight: impl Fn(WindowId) -> I,
    ) -> Vec<T> {
        self.in_sight(|window| {
            (!self.covered(window))
                .then(|| sight(window))
                .into_iter()
                .flatten()
        })
    }

    /// Poll the status sources once for the whole app, after the windows' own
    /// page and details choices have been updated.
    pub(crate) fn poll_status_page(&mut self) -> bool {
        use crate::source::status_page;

        let ids = self.windows.ids();
        let by_processor = ids
            .iter()
            .any(|id| crate::panes::status_page::drawn_by_processor(self, *id));
        self.data.status_page.drawn_by_processor(by_processor);
        let windows = ids
            .into_iter()
            .map(|id| {
                let window = self.windows.get_mut(id);
                let mut sight = window.status_page_sight.clone();
                if let Some(details) = window
                    .status_page_sight
                    .as_mut()
                    .and_then(|sight| sight.details.as_mut())
                {
                    details.scroll = None;
                }
                if !window.on_screen || window.gate.looks_only() {
                    sight = None;
                }
                (id, sight)
            })
            .collect();
        let live = Shown::peek(&self.live).as_ref();
        status_page::poll(live, &mut self.data, windows)
    }

    /// The chats every window shows ([`Self::shown_chats`]).
    pub(crate) fn chats_in_sight(&self) -> Vec<(Subject, Key)> {
        self.in_sight(|window| self.shown_chats(window))
    }

    /// Only a Fonso's own chat pane in an active window can count the turn
    /// as seen. A transcript reader or open call may show another session.
    pub(super) fn active_fonso_chats(&self) -> Vec<String> {
        self.in_sight(|id| {
            if self.can_see_chat(id) {
                self.own_chat_panes(id)
                    .into_iter()
                    .map(|(agent, _)| agent)
                    .collect()
            } else {
                Vec::new()
            }
        })
    }

    /// A session visit can be open with its Chat tab hidden or another pane zoomed.
    pub(super) fn active_quick_chats(&self) -> Vec<RowKey> {
        self.in_sight(|id| {
            if !self.can_see_chat(id) {
                return None;
            }
            let visit = crate::source::quick_sessions::area::visit(self, id)?;
            visit.chat_shown()?;
            Some(visit.shown.row.clone())
        })
    }

    fn can_see_chat(&self, id: WindowId) -> bool {
        let window = self.windows.get(id);
        window.on_screen
            && *window.window_active
            && !window.gate.looks_only()
            && !crate::module_health::hides_panes(self, id)
    }

    /// The quick sessions' chats every window shows, each under its whole
    /// key ([`Self::shown_quick_chats`]). They are never among
    /// [`Self::chats_in_sight`], whose readers know a chat by its harness
    /// and session alone, and would take two computers' sessions, or an
    /// ordinary chat with the same pair, for one.
    pub(crate) fn quick_chats_in_sight(&self) -> Vec<(Subject, QuickChatKey)> {
        self.in_sight(|window| self.shown_quick_chats(window))
    }

    /// The quick session's chat the window `which` shows, if any, under its
    /// own subject.
    pub(crate) fn shown_quick_chats(&self, which: impl Which) -> Vec<(Subject, QuickChatKey)> {
        crate::source::quick_sessions::area::visit(self, which)
            .iter()
            .map(|visit| {
                let chat = &visit.shown.chat;
                (Subject::quick(chat), chat.clone())
            })
            .collect()
    }

    /// The quick session's chat that the window `which` shows under this subject.
    pub(crate) fn quick_chat_of(&self, which: impl Which, subject: &str) -> Option<QuickChatKey> {
        let mut shown = self.shown_quick_chats(which).into_iter();
        let (_, chat) = shown.find(|(shown, _)| shown.key() == subject)?;
        Some(chat)
    }

    pub(crate) fn poll_media_approvals(&mut self) -> bool {
        let live = Shown::peek(&self.live).as_ref();
        let agents = if live.is_some() {
            self.windows
                .ids()
                .into_iter()
                .filter(|&window| {
                    let window = self.windows.get(window);
                    window.on_screen && !window.gate.looks_only()
                })
                .flat_map(|window| self.own_chat_panes(window))
                .filter(|(_, key)| !key.0.is_empty() && !key.1.is_empty())
                .map(|(agent, _)| agent)
                .collect()
        } else {
            HashSet::new()
        };
        source::media_approvals::poll(live, &mut self.data, agents, self.model.now)
    }

    /// Spending cards and writable chats can name a key in this computer's vault.
    pub(crate) fn spend_sign_ins_in_sight(&self) -> bool {
        use alfonso_core::wire::consent::Spending;

        let paused = |key: &Key| {
            self.data.chat_now(key).is_some_and(|now| {
                now.ending_run()
                    .and_then(|run| run.spend_limit_paused())
                    .is_some_and(|limit| {
                        limit.scope == "sign_in"
                            && limit.id.as_deref().is_some_and(|id| !id.is_empty())
                    })
            })
        };
        self.windows.ids().into_iter().any(|which| {
            let window = self.windows.get(which);
            if !window.on_screen || window.gate.looks_only() {
                return false;
            }
            if let Some(crate::dialog::Dialog::Ask(opened)) = &*window.dialog
                && opened.is_approval()
                && !opened.read_only()
                && self.data.approvals.computer_of(&opened.id).is_none()
                && self
                    .data
                    .approvals
                    .cards
                    .get(&opened.id)
                    .and_then(|card| card.spend_scope.as_ref())
                    .is_some_and(|scope| {
                        scope
                            .credential_id
                            .as_deref()
                            .is_some_and(|id| !id.is_empty())
                            && match &scope.kind {
                                Spending::Limit(limit) => limit == "sign_in",
                                Spending::Media(_) => true,
                                Spending::Unreadable => false,
                            }
                    })
            {
                return true;
            }
            if crate::module_health::hides_panes(self, which) {
                return false;
            }
            self.own_chat_panes(which)
                .into_iter()
                .any(|(agent, key)| !self.data.elsewhere(&agent) && paused(&key))
                || source::quick_sessions::area::visit(self, which).is_some_and(|visit| {
                    let chat = &visit.shown.chat;
                    visit.chat_shown().is_some()
                        && source::stats_reads::quick_place(&self.data, chat)
                            == Some(alfonso_core::panes::stats::reads::Place::Here)
                        && paused(&chat.listed())
                })
        })
    }

    /// The run, chart-step and work transcripts every window shows.
    pub(super) fn transcripts_in_sight(&self) -> Vec<(Subject, Key)> {
        self.in_sight(|window| self.shown_transcripts(window))
    }

    pub(super) fn shown_transcripts(&self, which: WindowId) -> Vec<(Subject, Key)> {
        self.shown_chart_chat(which)
            .into_iter()
            .chain(self.shown_work_chat(which))
            .chain(crate::dialog::run_transcript::shown_chat(self, which))
            .collect()
    }

    /// The panes every window shows that need their Alfonso's own chat
    /// ([`Self::shown_home_chats`]).
    pub(super) fn home_chats_in_sight(&self) -> Vec<(u64, views::Component, Key)> {
        self.in_sight(|window| self.shown_home_chats(window))
    }

    /// The Alfonsos every window shows, each window's own `focus` first. A
    /// window whose page a quick session covers shows none.
    pub(super) fn agents_in_sight(&self) -> Vec<String> {
        self.on_pages_in_sight(|window| self.page_agents(window))
    }

    /// The Alfonsos of every window's page, covered or not, whose computers'
    /// plan watches stay open: closing one costs a fresh list on Back.
    pub(super) fn agents_on_pages(&self) -> Vec<String> {
        self.in_sight(|window| self.page_agents(window))
    }

    /// Rail and Fleet can mark failures without a chat pane being open. The
    /// rail's outside-the-filter rows already count as agents on open pages.
    pub(super) fn fleet_agents_to_mark(&self) -> Vec<String> {
        if !self.data.links.can_link() {
            return Vec::new();
        }
        let lists: Vec<_> = self
            .windows
            .ids()
            .into_iter()
            .filter_map(|id| {
                let window = self.windows.get(id);
                let rail_shows_fonsos = !*window.rail_open || !window.quick_sessions.sessions;
                let shows_fleet = || {
                    self.panes_in_sight(id)
                        .iter()
                        .any(|(_, component)| *component == views::Component::Fleet)
                };
                (rail_shows_fonsos || shows_fleet()).then_some(&*window.rail_list)
            })
            .collect();
        self.model
            .agents
            .iter()
            .filter(|agent| {
                lists.iter().any(|list| list.admits(agent))
                    && !agent
                        .place
                        .as_ref()
                        .is_some_and(|place| place.is_archived())
            })
            .map(|agent| agent.id.clone())
            .collect()
    }

    fn page_agents(&self, which: WindowId) -> Vec<String> {
        alfonso_core::live_context::shown_agents(
            Some(self.windows.get(which).focus.clone()),
            self.shown_agents(which).into_iter().map(str::to_owned),
        )
    }

    /// The Alfonsos whose own chat's context is read: those every window
    /// shows ([`Self::agents_in_sight`]), then each one whose details dialog
    /// a window holds, whose Memory row names the memory pack Magic Context
    /// applies to that chat, and the one whose memories a window's Simulator
    /// chooses: its runner is learned with these reads, and Magic Context
    /// takes no chat without its runner. Only the context reads take these
    /// two; the other reads of an Alfonso stay with what is shown.
    pub(crate) fn context_agents_in_sight(&self) -> Vec<String> {
        let mut agents = self.agents_in_sight();
        add_new(
            &mut agents,
            self.in_sight(|window| {
                crate::dialog::details::held_agents(self, window)
                    .into_iter()
                    .map(str::to_owned)
                    .chain(crate::source::magic_context::simulator::picked_agent(
                        self, window,
                    ))
                    .collect::<Vec<_>>()
            }),
        );
        agents
    }

    /// The Alfonso groups with an Artifacts pane in sight in any window.
    pub(super) fn artifacts_in_sight(&self) -> HashSet<String> {
        self.on_pages_in_sight(|window| self.shown_artifacts(window))
            .into_iter()
            .collect()
    }

    /// The Alfonso groups with an Artifacts pane on any window's page,
    /// covered or not. Paired computers' lists follow these: with none
    /// wanted, the watches of their artifacts close.
    pub(super) fn artifacts_on_pages(&self) -> HashSet<String> {
        self.in_sight(|window| self.shown_artifacts(window))
            .into_iter()
            .collect()
    }

    /// The visible chat subjects with a known session in the window
    /// `which`, and the key each is read by.
    pub(crate) fn shown_chats(&self, which: impl Which) -> Vec<(Subject, Key)> {
        let mut shown = self.chats_panes_show(which);
        // An open call shows its chat too: its count and its steps go to the
        // calls stored after it opened, so the chat goes on being read while
        // it is open, also where no pane shows that chat.
        if let Some(call) = self.call_only_chat(which, &shown) {
            shown.push(call);
        }
        shown
    }

    /// The chats that panes and readers show in the window `which`, each
    /// under its subject.
    fn chats_panes_show(&self, which: impl Which) -> Vec<(Subject, Key)> {
        self.own_chat_panes(which)
            .into_iter()
            .map(|(agent, key)| (Subject::Alfonso(agent), key))
            .chain(self.shown_chart_chat(which))
            .chain(self.shown_work_chat(which))
            // A run's transcript opened from a Runs execution's detail,
            // read only while its reader is open.
            .chain(crate::dialog::run_transcript::shown_chat(self, which))
            .collect()
    }

    /// Only chat panes, not transcript readers or the call dialog's watch.
    fn own_chat_panes(&self, which: impl Which) -> Vec<(String, Key)> {
        let root = &self.view_of(which).root;
        let panes = self.panes_in_sight(which);
        root.group_subjects()
            .into_iter()
            .filter(|(group, _)| {
                panes.iter().any(|(pane, component)| {
                    component.is_chat() && root.group_of(*pane) == Some(*group)
                })
            })
            .filter_map(|(_, agent)| {
                self.agent(agent)?;
                Some((agent.to_owned(), self.data.chat_of(agent)?))
            })
            .collect()
    }

    /// The chat of the call open on top in the window `which`, under the
    /// subject it was opened in, when none of `in_sight` shows that chat
    /// already.
    fn call_only_chat(
        &self,
        which: impl Which,
        in_sight: &[(Subject, Key)],
    ) -> Option<(Subject, Key)> {
        let Some(crate::dialog::Dialog::Call(opened)) = &*self.windows.get(which).dialog else {
            return None;
        };
        opened.shown_chat().filter(|(subject, _)| {
            // A quick session's chat is never among the others.
            !matches!(subject, Subject::Quick(_))
                && !in_sight
                    .iter()
                    .any(|(shown, _)| shown.key() == subject.key())
        })
    }

    /// The chat that only the call open on top of the window `which` shows:
    /// no pane or reader of that window shows it.
    pub(crate) fn chat_only_a_call_shows(&self, which: impl Which) -> Option<(Subject, Key)> {
        self.call_only_chat(which, &self.chats_panes_show(which))
    }

    pub(super) fn shown_chart_chat(&self, which: impl Which) -> Option<(Subject, Key)> {
        use crate::dialog::{Dialog, step};
        use crate::panes::run_chart::READER_PANE;
        if let Some(Dialog::RunChart(opened)) = &*self.windows.get(which).dialog {
            return opened.session(self);
        }
        let step = step::held(self, which).find(|step| step.pane == READER_PANE)?;
        self.windows
            .get(which)
            .covered_dialogs
            .iter()
            .rev()
            .find_map(|(dialog, _)| {
                let Dialog::RunChart(opened) = dialog else {
                    return None;
                };
                opened.session(self).filter(|(_, key)| step.log == *key)
            })
    }

    pub(super) fn shown_work_chat(&self, which: impl Which) -> Option<(Subject, Key)> {
        use crate::dialog::{Dialog, step, work};
        if let Some(work) = work::opened(self, which) {
            return work.reader();
        }
        let step = step::held(self, which).find(|step| step.pane == work::PANE)?;
        self.windows
            .get(which)
            .covered_dialogs
            .iter()
            .rev()
            .find_map(|(dialog, _)| {
                let Dialog::Work(work) = dialog else {
                    return None;
                };
                work.reader().filter(|(_, key)| step.log == *key)
            })
    }

    /// Whether the window `which` has a live Members pane in sight.
    pub(crate) fn room_members_shown(&self, which: impl Which) -> bool {
        self.model.source == alfonso_core::model::Source::Live
            && self
                .shown_panes(which)
                .iter()
                .any(|(_, component)| *component == views::Component::RoomMembers)
    }

    /// The live Room panes in the window `which`, which share the picked
    /// room.
    pub(crate) fn room_posts_shown(&self, which: impl Which) -> Vec<u64> {
        if self.model.source != alfonso_core::model::Source::Live {
            return Vec::new();
        }
        self.shown_panes(which)
            .into_iter()
            .filter_map(|(pane, component)| (component == views::Component::Room).then_some(pane))
            .collect()
    }

    /// The room panes the window `which` shows, with the room dialog's
    /// reader while its dialog shows a room.
    pub(super) fn room_panes_shown(&self, which: impl Which) -> Vec<u64> {
        let mut posts = self.room_posts_shown(which);
        if crate::dialog::room::opened(self, which).is_some() {
            posts.push(crate::dialog::room::PANE);
        }
        posts
    }

    /// The rooms the window `which` holds, each with whether it shows it:
    /// the picked room or the room list's, and its room dialog's.
    fn room_hosts(&self, which: WindowId) -> Vec<(String, bool)> {
        use crate::dialog::room as reading;
        let shown = !self.room_posts_shown(which).is_empty() || self.room_members_shown(which);
        let picked = shown
            .then(|| self.picked_room_id(which))
            .flatten()
            .map(str::to_owned);
        let place = picked.clone().or_else(|| {
            let own = &self.windows.get(which).panes;
            own.room_list.held().map(str::to_owned)
        });
        let room = reading::held(self, which).map(|opened| opened.request.room.clone());
        let room_shown = reading::opened(self, which).is_some()
            && room
                .as_ref()
                .is_some_and(|id| self.data.rooms.rows.contains_key(id));
        [
            place.map(|id| (id, picked.is_some())),
            room.map(|id| (id, room_shown)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Keeps every room some window holds, and returns those some window
    /// shows, whose watch and read the poll keeps up.
    pub(super) fn sync_room_hosts(&mut self) -> Vec<String> {
        let hosts = self.in_sight(|window| self.room_hosts(window));
        let held: Vec<_> = hosts
            .iter()
            .map(|(id, shown)| (id.as_str(), *shown))
            .collect();
        self.data.sync_room_hosts(&held);
        let ids: Vec<_> = held.iter().map(|(id, _)| *id).collect();
        self.panes.room_posts.keep_history(&ids);
        let mut shown = Vec::new();
        add_new(
            &mut shown,
            hosts
                .iter()
                .filter(|(_, visible)| *visible)
                .map(|(id, _)| id.clone()),
        );
        shown
    }

    /// Keeps every window's rooms ([`Self::sync_room_hosts`]), and runs the
    /// room panes of the window whose frame this is: what they do moves its
    /// own scroll and keyboard, and each window keeps its own panes'
    /// requests. Returns the rooms some window shows, the rooms that want an
    /// older page, and whether a mark or notice changed.
    pub(super) fn poll_rooms(&mut self, tx: &mut Tx) -> (Vec<String>, HashSet<String>, bool) {
        let showing = self.sync_room_hosts();
        let own = self.room_panes_shown(tx.window_key());
        let (older, changed) = crate::panes::room_posts::poll(self, &own, tx);
        (showing, older, changed)
    }

    /// Keeps each window's chat readers to the chat panes that window
    /// shows and their levels, whichever window's frame runs the poll: a
    /// window at rest draws no frame of its own to do it.
    pub(crate) fn sync_all_chat_panes(&mut self) -> bool {
        let (drawn, _) = self.draw_chat_lists();
        self.sync_held_chat_panes() || drawn
    }

    /// The part of [`Self::sync_all_chat_panes`] for the chats that aren't
    /// drawn from a list.
    pub(super) fn sync_held_chat_panes(&mut self) -> bool {
        self.windows
            .ids()
            .into_iter()
            .fold(false, |changed, window| {
                self.sync_held_panes_of(window) | changed
            })
    }

    /// The live Reader panes in the window `which`, whose reads the poll
    /// starts.
    pub(crate) fn readers_shown(&self, which: impl Which) -> Vec<u64> {
        if self.model.source != alfonso_core::model::Source::Live {
            return Vec::new();
        }
        self.shown_panes(which)
            .into_iter()
            .filter_map(|(pane, component)| (component == views::Component::Reader).then_some(pane))
            .collect()
    }

    /// The Memories and Dreamer panes in sight in the window `which`, each
    /// with its Alfonso and the Alfonso's project.
    pub(crate) fn magic_context_panes(
        &self,
        which: impl Which,
    ) -> Vec<(u64, views::Component, &alfonso_core::model::Agent, &str)> {
        let root = &self.view_of(which).root;
        self.panes_in_sight(which)
            .into_iter()
            .filter_map(|(pane, component)| {
                if !matches!(
                    component,
                    views::Component::Memories | views::Component::Dreamer
                ) {
                    return None;
                }
                let (_, agent) = root.pane_subject(pane)?;
                let agent = self.model.agent(agent)?;
                let project = agent.project_id.as_deref().filter(|id| !id.is_empty())?;
                Some((pane, component, agent, project))
            })
            .collect()
    }

    /// The Alfonsos every window shows a Shells pane of.
    pub(crate) fn shells_in_sight(&self) -> Vec<String> {
        self.in_sight(|window| {
            let root = &self.view_of(window).root;
            self.shown_panes(window)
                .into_iter()
                .filter(|(_, component)| *component == views::Component::Shells)
                .filter_map(|(pane, _)| root.pane_subject(pane).map(|(_, agent)| agent.to_owned()))
                .collect::<Vec<_>>()
        })
    }

    /// The window `which`'s Alfonso groups with an Artifacts pane on the page
    /// it shows.
    pub(super) fn shown_artifacts(&self, which: impl Which) -> HashSet<String> {
        let root = &self.view_of(which).root;
        let panes = self.shown_panes(which);
        root.group_subjects()
            .into_iter()
            .filter(|(group, agent)| {
                self.model.agent(agent).is_some()
                    && panes.iter().any(|(pane, component)| {
                        *component == views::Component::Artifacts
                            && root.group_of(*pane) == Some(*group)
                    })
            })
            .map(|(_, agent)| agent.to_owned())
            .collect()
    }

    /// Visible panes that need their Alfonso's own chat (the session
    /// Prefrontal's fleet row names) read even when no chat pane shows it.
    pub(super) fn shown_home_chats(&self, which: impl Which) -> Vec<(u64, views::Component, Key)> {
        let root = &self.view_of(which).root;
        self.panes_in_sight(which)
            .into_iter()
            .filter_map(|(pane, component)| {
                if !matches!(
                    component,
                    views::Component::StepLog | views::Component::ContextMap
                ) {
                    return None;
                }
                let (_, agent) = root.pane_subject(pane)?;
                self.agent(agent)?;
                self.data.chat_of(agent).map(|key| (pane, component, key))
            })
            .collect()
    }

    /// The chats whose context states a covered page's maps and Chat panes
    /// draw, each with whether a map does. They are kept, so Back shows each
    /// message as it was marked, and not read again meanwhile.
    pub(super) fn covered_map_chats(&self) -> Vec<(bool, Key)> {
        self.in_sight(|window| {
            let root = &self.view_of(window).root;
            let panes = if self.covered(window) {
                self.shown_panes(window)
            } else {
                Vec::new()
            };
            panes.into_iter().filter_map(move |(pane, component)| {
                let map = component == views::Component::ContextMap;
                if !map && !component.is_chat() {
                    return None;
                }
                let (_, agent) = root.pane_subject(pane)?;
                Some((map, self.data.chat_of(agent)?))
            })
        })
    }

    /// Joins the step feed's counts for each chat whose steps a window
    /// shows: an Alfonso's Step log, the Steps tab beside a delegated or a
    /// run's transcript, and an open step's list.
    pub(super) fn poll_step_log_counts(&mut self) -> bool {
        use alfonso_core::panes::work_side::SideTab;
        let mut sessions: HashSet<_> = self
            .home_chats_in_sight()
            .into_iter()
            .filter_map(|(_, kind, key)| (kind == views::Component::StepLog).then_some(key))
            .collect();
        for (tab, worker) in crate::dialog::work::sides_in_sight(self) {
            if tab == SideTab::Steps {
                sessions.insert(worker.key);
            }
        }
        for window in self.windows.ids() {
            sessions.extend(crate::dialog::step::held_chats(self, window).cloned());
            let run = crate::dialog::run_transcript::steps_in_sight(self, window);
            sessions.extend(run.map(|(chat, _)| chat));
        }
        self.data.set_step_log_details(&sessions);
        crate::panes::step_log::poll_counts(self, sessions)
    }
}
