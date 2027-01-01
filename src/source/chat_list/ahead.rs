//! Read the messages at the end of a chat already on a pane. A speculative
//! screen never enters the desktop's list of visible screens.

use super::*;

const START: Millis = 60_000;
const AGAIN: Millis = 60 * 60_000;
const FAILED: Millis = 10 * 60_000;
const DIRECT: &str = "session-read-direct/v1";
const THIRD_PARTY: &str = "thalamus-harness";

pub(crate) struct AheadPane {
    pub(crate) chat: Key,
    pub(crate) focused: bool,
}

pub(crate) struct AheadScreens<'a> {
    pub(crate) screen: Screen,
    pub(crate) panes: &'a [AheadPane],
}

#[derive(Default)]
pub(super) struct Ahead {
    pub(super) active: Option<Active>,
    attempted: HashMap<Key, Attempt>,
    pub(super) due: Option<Millis>,
    local_direct: Option<u64>,
}

pub(super) struct Active {
    pub(super) chat: Key,
    id: AskId,
    screen: Option<Screen>,
}

struct Attempt {
    visit: u64,
    retry_at: Millis,
    failed: bool,
}

impl Ahead {
    pub(super) fn owns(&self, chat: &Key, id: AskId) -> bool {
        self.active
            .as_ref()
            .is_some_and(|active| active.chat == *chat && active.id == id)
    }
}

impl Data {
    pub(in crate::source) fn observe_chat_read_ahead(
        &mut self,
        epoch: u64,
        catalog: &subc_client_rs::CatalogList,
    ) {
        ShownBy::quiet(&mut self.chat_lists).ahead.local_direct = catalog
            .modules
            .iter()
            .any(|module| {
                module.module_id == THIRD_PARTY
                    && module.is_running()
                    && module
                        .capabilities
                        .as_ref()
                        .is_some_and(|caps| caps.provides.iter().any(|cap| cap == DIRECT))
            })
            .then_some(epoch);
    }
}

fn harness_can_read_ahead(
    data: &Data,
    harness: &str,
    conn: &Conn,
    local_direct: Option<u64>,
) -> bool {
    harness == "broca"
        || match conn {
            Conn::Here(consumer) => local_direct == Some(consumer.current_epoch()),
            Conn::Paired { fingerprint, link, .. } => data.computer_bindings.get(fingerprint)
                .filter(|binding| matches!(&binding.computer, alfonso_core::wire::bindings::Computer::Paired { link: held, .. } if std::sync::Arc::ptr_eq(held, link)))
                .is_some_and(|binding| data.details_actions.offers.catalog(fingerprint, binding)
                    .is_some_and(|catalog| catalog.provides(binding, THIRD_PARTY, DIRECT))),
        }
}

fn can_read_ahead(data: &Data, chat: &Key) -> bool {
    let lists = ShownBy::peek(&data.chat_lists);
    let Some(route) = lists.by.get(chat).and_then(|record| record.route.as_ref()) else {
        return false;
    };
    if !harness_can_read_ahead(data, &chat.0, &route.conn, lists.ahead.local_direct) {
        return false;
    }
    let Some(computer) = route.paired() else {
        return true;
    };
    let inventory = Shown::peek(&data.computers).inventory.as_ref();
    let device = inventory.and_then(|inventory| {
        inventory
            .devices
            .iter()
            .find(|it| it.fingerprint == computer)
    });
    alfonso_core::panes::computers::may_read_ahead(device)
}

impl Live {
    pub(super) fn read_chat_ahead(&self, data: &mut Data, shown: Option<AheadScreens<'_>>) {
        if shown.is_none() {
            self.leave_chat_ahead(data);
        }
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let before = lists.ahead.due.take();
        if let Some(active) = &lists.ahead.active {
            let in_flight = lists.tasks.contains_key(&(active.chat.clone(), active.id));
            let queued = lists
                .waiting
                .iter()
                .any(|wait| wait.chat == active.chat && wait.ask.id == active.id);
            if in_flight || queued {
                return;
            }
            self.leave_chat_ahead(data);
            ShownBy::quiet(&mut data.chat_lists).ahead.active = None;
        }
        if let Some(shown) = shown.filter(|shown| !shown.panes.is_empty()) {
            self.start_chat_ahead(data, shown);
        }
        if before != ShownBy::peek(&data.chat_lists).ahead.due {
            self.set_chat_alarm(data);
        }
    }

    fn start_chat_ahead(&self, data: &mut Data, shown: AheadScreens<'_>) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let now = lists.clock.now();
        if now < START {
            lists.ahead.due = Some(START);
            return;
        }
        let mut candidate = None;
        for pane in shown.panes {
            if !can_read_ahead(data, &pane.chat) {
                continue;
            }
            let lists = ShownBy::quiet(&mut data.chat_lists);
            let Some(record) = lists.by.get_mut(&pane.chat) else {
                continue;
            };
            if let Some(attempt) = lists.ahead.attempted.get(&pane.chat) {
                if attempt.failed && attempt.visit == record.visit {
                    continue;
                }
                if now < attempt.retry_at {
                    lists.ahead.due = lists.ahead.due.into_iter().chain([attempt.retry_at]).min();
                    continue;
                }
            }
            let rank = (pane.focused, record.touched);
            if candidate.as_ref().is_some_and(|(best, _)| *best >= rank) {
                continue;
            }
            let mut tasks = lists
                .tasks
                .iter()
                .filter(|((chat, _), _)| chat == &pane.chat);
            if !tasks.clone().any(|(_, task)| task.opened)
                || tasks.any(|(_, task)| task.read_over.is_some())
                || lists
                    .waiting
                    .iter()
                    .any(|waiting| waiting.chat == pane.chat)
                || lists
                    .screens
                    .iter()
                    .any(|(_, key, sees)| key == &pane.chat && sees.view == View::Simple)
            {
                continue;
            }
            if let Some(follow) = lists
                .chats
                .of(&pane.chat)
                .filter(|it| it.trouble().is_none())
            {
                let revision = record.revision;
                let short = if let Some((at, short)) = record.short_simple
                    && at == revision
                {
                    short
                } else {
                    let short = short_end(follow.held());
                    record.short_simple = Some((revision, short));
                    short
                };
                if short {
                    candidate = Some((rank, &pane.chat));
                }
            }
        }
        let Some((_, chat)) = candidate else { return };
        let lists = ShownBy::quiet(&mut data.chat_lists);
        let steps = lists.chats.show(
            shown.screen,
            chat,
            Sees {
                view: View::Simple,
                at_end: true,
                between: None,
            },
            || None,
            now,
        );
        let id = steps
            .iter()
            .flat_map(|step| &step.output.asks)
            .find_map(|ask| {
                matches!(
                    ask.what,
                    What::Read {
                        view: View::Simple,
                        of: Of::Before(_),
                        ..
                    }
                )
                .then_some(ask.id)
            });
        if let Some(id) = id {
            if let Some(record) = lists.by.get(chat) {
                lists.ahead.attempted.insert(
                    chat.clone(),
                    Attempt {
                        visit: record.visit,
                        retry_at: now + AGAIN,
                        failed: false,
                    },
                );
            }
            lists.ahead.active = Some(Active {
                chat: chat.clone(),
                id,
                screen: Some(shown.screen),
            });
            self.do_chat_steps(data, steps);
            self.send_chat_reads(data);
        } else {
            if let Some(record) = lists.by.get_mut(chat) {
                record.short_simple = Some((record.revision, false));
            }
            let left = lists.chats.leave(shown.screen, now);
            self.do_chat_steps(data, steps);
            self.do_chat_steps(data, left);
        }
    }

    pub(super) fn leave_chat_ahead(&self, data: &mut Data) {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        if let Some(screen) = lists
            .ahead
            .active
            .as_mut()
            .and_then(|active| active.screen.take())
        {
            let steps = lists.chats.leave(screen, lists.clock.now());
            self.do_chat_steps(data, steps);
        }
    }

    /// True for a speculative answer not shared by a visible Conversation pane.
    pub(super) fn finish_ahead_read(
        &self,
        data: &mut Data,
        (chat, id): &(Key, AskId),
        event: &Event,
        failed: bool,
    ) -> bool {
        let lists = ShownBy::quiet(&mut data.chat_lists);
        if !lists.ahead.owns(chat, *id) || !matches!(event, Event::Answer(..)) {
            return false;
        }
        let speculative = !lists
            .screens
            .iter()
            .any(|(_, key, sees)| key == chat && sees.view == View::Simple);
        if failed && let Some(attempt) = lists.ahead.attempted.get_mut(chat) {
            attempt.failed = true;
            if let Some(record) = lists.by.get(chat) {
                attempt.visit = record.visit;
            }
            attempt.retry_at = lists.clock.now() + FAILED;
        }
        // Don't ask for a second page or retry a failed page on behalf of the hidden screen.
        self.leave_chat_ahead(data);
        ShownBy::quiet(&mut data.chat_lists).ahead.active = None;
        speculative
    }
}

fn short_end(held: &Held) -> bool {
    held.runs(View::Simple).last().is_some_and(|run| {
        !run.old
            && run.stretch.before.is_none()
            && run.stretch.from.is_some()
            && run.entries.len() < ROOM.chat.read as usize
    })
}
