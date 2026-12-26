//! What the app knows of a chat beside its list, for the chats on a screen
//! ([`Beside`]): whose chat it is, how its asks stand, what Magic Context said
//! of its messages, the views its calls are worded by, and the person's
//! messages that this app sent.
//!
//! A Fonso's chat, a quick session's and the transcript of a run or a worker
//! differ in this alone: who speaks and to whom, and what can be done there.
//!
//! A pass asks for all of it for every chat on a screen, so it is at hand by
//! then ([`App::refresh_chat_beside`]). What the rows were made with is asked
//! again only when the version of something it comes from is another one
//! ([`Heard`]).

use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use alfonso_chat::ask_calls::Standing;
use alfonso_chat::context::MessageState;
use alfonso_chat::list::making::About;
use alfonso_chat::list::now::Now;
use alfonso_chat::list::screens::{Beside, Heard, Reading, Screens};
use alfonso_chat::list::shared::{Held, Kind, State};
use alfonso_chat::list::shown::Unsent;
use alfonso_chat::list::thing::{Outside, SentHere, Setting};
use alfonso_chat::rows::steps::Thing;
use alfonso_core::model::AgentState;
use alfonso_core::panes::call_dialog::cache::Cache;
use alfonso_core::panes::chat_working::working_since;
use alfonso_core::wire::ask_calls::{AskCalls, Ended};
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::map_states::MapStates;
use alfonso_core::wire::outbox;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{Key, QueuedSend};
use serde_json::Value;

use super::App;
use crate::chat;
use crate::chat::items::{Entry, Item};
use crate::chat::pane::Titles;
use crate::chat::ring::Controls;
use crate::chat::subject::Subject;
use crate::shown::{Shown, ShownBy};
use crate::source::call_dialog::running::{self, Inputs};
use crate::source::chat_list::Lists;

/// A chat on a screen, and whose it is there.
#[derive(Clone, PartialEq)]
pub(crate) struct OnScreen {
    pub of: Reading,
    pub subject: Subject,
}

impl OnScreen {
    pub(crate) fn new(chat: &Key, subject: Subject) -> Self {
        // The transcript of a run can be the very chat of a Fonso that stands in
        // a pane at the same time, and names its speakers in its own way.
        let by = subject.read_only().then(|| subject.key().into());
        let of = Reading {
            chat: chat.clone(),
            by,
        };
        Self { of, subject }
    }
}

/// What is kept of one chat for as long as the feed holds it.
pub(crate) struct ChatBeside {
    subject: Subject,
    setting: Setting,
    /// The person's messages to it that this app holds, in the order they were
    /// sent, for the end of the chat.
    unsent: Vec<Unsent>,
    /// What this app says under each of them, and under those it couldn't
    /// delete, by the message's name.
    sent: HashMap<String, SentHere>,
    /// The asks its rows name.
    asks: BTreeSet<String>,
    /// What the rows were last told of.
    told: Versions,
    /// The view of each pin that a call in the chat names, by its revision.
    views: HashMap<String, Option<u64>>,
    /// The names of the stored messages that its rows show, oldest first.
    messages: Vec<String>,
    /// The number of the change that `views` and `messages` were gathered at.
    gathered: u64,
    /// How long the turn has run, in words. Empty while none runs.
    pub elapsed: String,
    /// Since when it runs, and what that was found from.
    works_since: Option<(WorksFrom, Option<i64>)>,
    /// How often it was looked for.
    #[cfg(test)]
    pub(crate) looked_since: usize,
    /// What the running call does, for a line that stands for the work.
    pub doing: String,
    doing_from: Option<Inputs>,
    /// The words of a wait that counts down. They have a cell of their own, so
    /// that a second passing draws one line again.
    pub countdown: Shown<String>,
    /// Its rows were on a screen while its history was all there. From then on
    /// they stay, also if the history is taken in once more.
    pub shows: bool,
    /// Which parts the keyboard's ring can act on besides those the rows name
    /// themselves, and what that was last made of.
    pub controls: Arc<Controls>,
    controls_of: Option<(bool, u64)>,
    /// What resumed web searches name in place of their own titles.
    pub titles: Arc<Titles>,
    pub(crate) searches: crate::source::call_dialog::Searches,
}

/// Everything that says since when a Fonso works. Finding it goes over all
/// entries that are held of the chat, so it is done only when one of these
/// values has changed.
#[derive(Clone, Copy, PartialEq, Eq)]
struct WorksFrom {
    /// The last pass that went over the chat's whole list. More words in a text
    /// change nothing of when a turn began or ended.
    whole: u64,
    /// When the app last heard that the chat is idle.
    idle: Option<i64>,
    /// The version of the messages this app sent.
    outbox: u64,
    /// What the Fonso's row in the rail says that he does, and since when.
    state: AgentState,
    since: i64,
}

/// The versions of what rows are made with beside the list.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct Versions {
    names: u64,
    asks: (u64, u64),
    marks: Option<u64>,
    views: u64,
}

/// What stands beside the chats this window's poll draws. Kept apart from
/// [`super::chat_screens::ChatScreens`], because a chat keeps it while no pane
/// shows it.
#[derive(Default)]
pub(crate) struct ChatsBeside {
    by: HashMap<Reading, ChatBeside>,
    /// Which asks wait for the person, and a number that rises when others do.
    waiting: (HashSet<String>, u64),
    /// The chats that are recordings: nothing is sent to them or quoted of them.
    pub(crate) recorded: Shown<HashSet<Key>>,
    /// The day a saved chat reads as on.
    pub(crate) days: HashMap<Key, i64>,
}

impl ChatsBeside {
    pub(crate) fn is_recorded(&self, chat: &Key) -> bool {
        self.recorded.contains(chat)
    }

    pub(crate) fn of(&self, reading: &Reading) -> Option<&ChatBeside> {
        self.by.get(reading)
    }

    pub(crate) fn of_mut(&mut self, reading: &Reading) -> Option<&mut ChatBeside> {
        self.by.get_mut(reading)
    }

    /// The Fonsos' own chats. Their asks and what Magic Context says of their
    /// messages are read for them, and for nobody else.
    fn fonsos(&self) -> impl Iterator<Item = (&Key, &ChatBeside)> {
        let by = self.by.iter();
        let own = by.filter(|(_, beside)| matches!(beside.subject, Subject::Alfonso(_)));
        own.map(|(of, beside)| (&of.chat, beside))
    }

    /// The asks that the rows of each Fonso's chat name and that don't wait for
    /// the person, so far as is known. How each of them ended is read once.
    pub(crate) fn asks(&self) -> impl Iterator<Item = (&Key, Vec<&str>)> {
        self.fonsos().filter_map(|(chat, beside)| {
            let asks = beside.asks.iter().map(String::as_str);
            let asks: Vec<&str> = asks.filter(|ask| !self.waiting.0.contains(*ask)).collect();
            (!asks.is_empty()).then_some((chat, asks))
        })
    }

    /// The stored messages that the rows of each Fonso's chat show, oldest
    /// first, with the number of their last change.
    pub(crate) fn messages(&self) -> impl Iterator<Item = (&Key, u64, &[String])> {
        self.fonsos()
            .map(|(chat, beside)| (chat, beside.gathered, &*beside.messages))
    }

    pub(super) fn waits_for(&mut self, asks: &HashSet<String>) {
        if self.waiting.0 != *asks {
            self.waiting.0.clone_from(asks);
            self.waiting.1 += 1;
        }
    }

    /// Lets go of the chats that aren't held any more.
    pub(super) fn keep(&mut self, held: impl Fn(&Key) -> bool) {
        self.by.retain(|of, _| held(&of.chat));
    }

    /// The chat's countdown reads this now. Says whether that is another one.
    pub(super) fn count_down(&mut self, of: &Reading, words: String) -> bool {
        let Some(beside) = self.by.get_mut(of) else {
            return false;
        };
        let differs = *Shown::peek(&beside.countdown) != words;
        if differs {
            *beside.countdown = words;
        }
        differs
    }
}

/// One chat's facts at hand for a pass.
pub(super) struct Here<'a> {
    of: &'a Reading,
    kept: &'a ChatBeside,
    names: &'a alfonso_core::model::Model,
    calls: &'a AskCalls,
    waiting: &'a HashSet<String>,
    marks: Option<(&'a MapStates, SessionRef)>,
    views: &'a Cache,
    /// What the computer that serves the chat is called.
    computer: String,
    /// The app's clock now, and the one that moves once a minute.
    clock: (i64, i64),
    /// The asks that rows asked about in this pass.
    asked: RefCell<BTreeSet<String>>,
    /// The words of a wait that counts down, and when they change.
    pub countdown: RefCell<String>,
    pub due: Cell<Option<Duration>>,
}

impl Outside for Here<'_> {
    fn name(&self, agent: &str) -> Option<String> {
        self.names.agent(agent).map(|agent| agent.name.clone())
    }

    fn standing(&self, ask: &str) -> Standing {
        // Nobody asks on a quick session's behalf.
        if self.kept.subject.quick_chat().is_some() {
            return Standing::Checking;
        }
        if !self.kept.asks.contains(ask) {
            self.asked.borrow_mut().insert(ask.to_owned());
        }
        if self.waiting.contains(ask) {
            return Standing::Open;
        }
        let ended = self.calls.ending(ask);
        ended.map_or(Standing::Checking, |ended: &Ended| {
            Standing::Ended(ended.clone())
        })
    }

    fn mark(&self, message: &str) -> Option<&MessageState> {
        let (states, session) = self.marks.as_ref()?;
        states.state(session, message)
    }

    fn summary(&self, pin: &str) -> Option<&Value> {
        self.views.summary(&self.of.chat, pin)?.1
    }

    fn sent(&self, message: &str) -> Option<SentHere> {
        self.kept.sent.get(message).cloned()
    }
}

impl Beside for Here<'_> {
    fn setting(&self) -> &Setting {
        &self.kept.setting
    }

    fn outside(&self) -> &dyn Outside {
        self
    }

    fn unsent(&self) -> &[Unsent] {
        &self.kept.unsent
    }

    fn ending(&self, now: &Now) -> Option<Arc<Item>> {
        self.countdown.borrow_mut().clear();
        self.due.set(None);
        // A transcript is the record of a run. How the chat's last turn ended
        // belongs to whoever goes on with the chat.
        let run = now
            .ending_run()
            .filter(|_| !self.kept.subject.read_only())?;
        let zone = self.kept.setting.zone;
        let (app, minute) = self.clock;
        let timed = if run.retry_wait().is_some() {
            let heard = now.retry_received_at();
            let line = run.retry_at(heard.unwrap_or(app), app);
            line.map(|(line, next)| (line, next.filter(|_| heard.is_some())))
        } else if let Some(reset) = run.account_limit_reset() {
            let line = run.ending(app, zone);
            line.map(|line| (line, reset.next_wake(app, zone)))
        } else if let Some(limit) = run.spend_limit_paused() {
            let next = alfonso_core::panes::spending::pause::next_change(&limit, app, zone);
            run.ending(app, zone).map(|line| (line, next))
        } else {
            let line = chat::live::run_ending(run, minute, zone, &self.computer);
            return line.map(|line| Arc::new(Item::Line(line)));
        };
        let (mut line, next) = timed?;
        self.due.set(next.map(|next| {
            let wait = u64::try_from(next.saturating_sub(app)).unwrap_or(0);
            Duration::from_millis(wait)
        }));
        *self.countdown.borrow_mut() = std::mem::take(&mut line.words);
        let line = chat::live::ending_line(run, line, true);
        Some(Arc::new(Item::Line(line)))
    }
}

/// What a message of the person's says of itself in its row.
fn standing_of(item: &Item) -> Option<SentHere> {
    let Item::User(user) = item else {
        return None;
    };
    Some(SentHere {
        standing: user.sending.clone(),
        files: user.files.clone(),
        not_deleted: None,
    })
}

impl App {
    /// Brings what stands beside each of `chats` up to date, and tells the
    /// screens what they have to ask again. Once in every poll, before the pass.
    pub(super) fn refresh_chat_beside(&mut self, chats: &[OnScreen]) {
        for OnScreen { of, subject } in chats {
            let chat = &of.chat;
            let setting = self.chat_setting(chat, subject);
            let (unsent, sent) = match subject {
                Subject::Alfonso(agent) => {
                    let sent = self.data.outbox.for_agent(agent).collect();
                    self.chat_unsent(chat, agent, sent)
                }
                Subject::Quick(_) => {
                    let sent = self.data.quick_sessions.chats.sent.for_agent(subject.key());
                    self.chat_unsent(chat, subject.key(), sent.collect())
                }
                _ => Default::default(),
            };
            let beside = &mut self.chats_beside.by;
            let kept = beside.entry(of.clone()).or_insert_with(|| ChatBeside {
                subject: subject.clone(),
                setting: setting.clone(),
                unsent: Vec::new(),
                sent: HashMap::new(),
                asks: BTreeSet::new(),
                told: Versions::default(),
                views: HashMap::new(),
                messages: Vec::new(),
                gathered: 0,
                elapsed: String::new(),
                works_since: None,
                #[cfg(test)]
                looked_since: 0,
                doing: String::new(),
                doing_from: None,
                countdown: Shown::default(),
                shows: false,
                controls: Arc::default(),
                controls_of: None,
                titles: Arc::default(),
                searches: Default::default(),
            });
            let of_fonso = matches!(subject, Subject::Alfonso(_));
            let inputs = (
                of_fonso && self.model.agent(subject.key()).is_some(),
                match of_fonso {
                    true => Shown::version(&self.data.ask_calls),
                    false => 0,
                },
            );
            if kept.controls_of.replace(inputs) != Some(inputs) {
                let controls = match subject {
                    Subject::Alfonso(_) => {
                        Controls::of_list(inputs.0, Shown::peek(&self.data.ask_calls))
                    }
                    Subject::Quick(_) => Controls::quick(),
                    _ => Controls::default(),
                };
                if *kept.controls != controls {
                    kept.controls = Arc::new(controls);
                }
            }
            if kept.subject != *subject {
                kept.subject = subject.clone();
            }
            kept.setting = setting;
            if kept.unsent != unsent {
                kept.unsent = unsent;
            }
            let names = kept.sent.keys().chain(sent.keys());
            let mut differs: Vec<String> = names
                .filter(|name| kept.sent.get(*name) != sent.get(*name))
                .cloned()
                .collect();
            differs.sort_unstable();
            differs.dedup();
            kept.sent = sent;
            if !differs.is_empty() {
                let news = Heard::Of(About::Sent, differs);
                self.data.chat_drawn.heard(of, &news);
            }
        }
        self.tell_chat_screens();
    }

    /// Tells every chat that was on a screen what it was made with and is
    /// another now, whether or not a screen shows it at the moment.
    fn tell_chat_screens(&mut self) {
        let waiting = self.chats_beside.waiting.1;
        let asks = (Shown::version(&self.data.ask_calls), waiting);
        let names = ShownBy::version(&self.model);
        let views = self.data.call_cache.revision();
        for (of, kept) in &mut self.chats_beside.by {
            let chat = &of.chat;
            let marks = self.data.chat_marks(chat).map(|marks| marks.revision);
            let now = Versions {
                names,
                asks,
                marks,
                views,
            };
            let then = std::mem::replace(&mut kept.told, now);
            let about = [
                (About::Name, then.names != now.names),
                (About::Standing, then.asks != now.asks),
                (About::Mark, then.marks != now.marks),
            ];
            let about: Vec<About> = about
                .into_iter()
                .filter_map(|(about, differs)| differs.then_some(about))
                .collect();
            if !about.is_empty() {
                self.data.chat_drawn.heard(of, &Heard::Any(about));
            }
            if then.views != now.views {
                let cache = &self.data.call_cache;
                let mut differs = Vec::new();
                for (pin, held) in &mut kept.views {
                    let now = cache.summary(chat, pin).map(|(revision, _)| revision);
                    if std::mem::replace(held, now) != now {
                        differs.push(pin.clone());
                    }
                }
                if !differs.is_empty() {
                    self.data.chat_drawn.heard(of, &Heard::Views(differs));
                }
            }
        }
    }

    fn chat_setting(&self, chat: &Key, subject: &Subject) -> Setting {
        let name = match subject {
            Subject::Alfonso(agent) => self.model.agent(agent).map(|agent| agent.name.clone()),
            Subject::Quick(_) => subject.quick_name().map(str::to_owned),
            Subject::Work { .. } => subject.work_name(self).map(str::to_owned),
            Subject::Run { .. } | Subject::Step { .. } => {
                subject.reader(self).map(|reader| reader.name)
            }
        };
        let name = name.unwrap_or_default();
        let name_of = |id: &str| self.model.agent(id).map(|agent| agent.name.clone());
        let names = subject.names(&name, &name_of);
        let writes = !subject.read_only();
        Setting {
            addressee: names.addressee,
            waits_for: match subject {
                Subject::Quick(_) => "the session".to_owned(),
                _ => name.clone(),
            },
            // A quick session has no way yet to take a message back.
            takes_back: matches!(subject, Subject::Alfonso(_)),
            ask_to: names.ask_to,
            ask_cards: writes,
            call_cards: writes && alfonso_chat::call_record::CALL_CARD,
            prompts: names.prompts,
            speaker: name,
            names_commands: true,
            chat: Some(chat.clone()),
            zone: self.zone(),
            now: self
                .chats_beside
                .days
                .get(chat)
                .copied()
                .unwrap_or(self.model.now),
        }
    }

    /// The person's messages in `chat` that this app still holds, which are
    /// `sent` to `agent`, as rows for the end of the chat, and what stands under
    /// each. One that the list has is drawn from its entry, with these words and
    /// choices.
    fn chat_unsent(
        &self,
        chat: &Key,
        agent: &str,
        sent: Vec<&outbox::Sent>,
    ) -> (Vec<Unsent>, HashMap<String, SentHere>) {
        let mut standings = HashMap::new();
        let held = self.data.held_chat_list(chat).map(|follow| follow.held());
        for (id, why) in &self.data.chat_not_deleted {
            if held.is_some_and(|held| held.entry(id).is_some()) {
                let why = Some(why.clone());
                let sent = SentHere {
                    not_deleted: why,
                    ..SentHere::default()
                };
                standings.insert(id.clone(), sent);
            }
        }
        if sent.is_empty() && self.data.chat_arrived.is_empty() {
            return (Vec::new(), standings);
        }
        // One that the list has already stays where it stood among them.
        let mut in_order = sent;
        for arrived in self.data.chat_arrived.iter().filter(|sent| {
            sent.agent == agent && (&sent.harness, &sent.session) == (&chat.0, &chat.1)
        }) {
            let at = in_order.iter().position(|sent| sent.at > arrived.at);
            in_order.insert(at.unwrap_or(in_order.len()), arrived);
        }
        let unsent = in_order
            .into_iter()
            .map(|sent| {
                let item = match alfonso_core::wire::quick_chat::listed_computer(chat) {
                    Some(_) => self.quick_sent_row(chat, held, sent),
                    None => self.sent_row(chat, agent, held, sent),
                };
                if let Some(mut standing) = standing_of(&item) {
                    let why = self.data.chat_not_deleted.get(&sent.id);
                    standing.not_deleted = why.cloned();
                    standings.insert(sent.id.clone(), standing);
                }
                Unsent {
                    id: sent.id.clone(),
                    item: Arc::new(item),
                }
            })
            .collect();
        (unsent, standings)
    }

    /// One message this app sent, as the chat shows it.
    fn sent_row(&self, chat: &Key, agent: &str, held: Option<&Held>, sent: &outbox::Sent) -> Item {
        let name = self.model.agent(agent).map(|agent| agent.name.as_str());
        let name = name.unwrap_or("This Fonso");
        let same =
            self.data.sent_computer(sent) && (&sent.harness, &sent.session) == (&chat.0, &chat.1);
        let entry = held.filter(|_| same).and_then(|held| held.entry(&sent.id));
        let now = self.data.chat_now(chat).filter(|_| same);
        let waits = !sent.steer && sent.state == outbox::SendState::Taken;
        let behind = now
            .filter(|now| waits && now.in_turn())
            .map(|now| outbox::Behind {
                name: name.to_owned(),
                send_now: now.promotable_ids(entry.into_iter()).next().is_some(),
            });
        let waits_for = entry
            .filter(|entry| entry.kind == Kind::Person && entry.state == State::Waiting)
            .and_then(QueuedSend::of_entry)
            .and_then(|send| send.wait_words());
        // Send again on a refused placement goes only to the chat the message
        // went to, while it is still where it goes.
        let moved = sent.placement_refusal().is_some() && !self.data.placement_destination(sent);
        let lost = self.data.out_of_reach(sent);
        let place = self.data.write_place(agent);
        let elsewhere = place.fingerprint() != sent.computer.as_deref()
            && !matches!(
                sent.state,
                outbox::SendState::NotSent(_) | outbox::SendState::Moving
            );
        let serving = self.data.serving_name(agent, sent.computer.as_deref());
        let item = chat::live::outgoing(
            sent,
            (behind.as_ref(), waits_for),
            name,
            outbox::Computers {
                moved_to: chat::files::target(&self.data, agent).elsewhere.as_deref(),
                serving: serving.as_deref(),
            },
            self.data.waiting_to_write(agent) || moved || lost || elsewhere,
            self.model.now,
            &self.clock,
        );
        let item = self.data.with_changed_runner(sent, item);
        chat::needs_program::shown(sent, &self.data.harness_programs, serving.as_deref(), item)
    }

    /// The same for one that a quick session's computer took. There is one place
    /// it can have gone to, and nobody sends it again.
    fn quick_sent_row(&self, chat: &Key, held: Option<&Held>, sent: &outbox::Sent) -> Item {
        const SESSION: &str = "The session";
        let entry = held.and_then(|held| held.entry(&sent.id));
        let now = self.data.chat_now(chat);
        let waits = sent.state == outbox::SendState::Taken;
        let behind = now
            .filter(|now| waits && now.in_turn())
            .map(|now| outbox::Behind {
                name: "the session".to_owned(),
                send_now: now.promotable_ids(entry.into_iter()).next().is_some(),
            });
        let waits_for = entry
            .filter(|entry| entry.kind == Kind::Person && entry.state == State::Waiting)
            .and_then(QueuedSend::of_entry)
            .and_then(|send| send.wait_words());
        // A script's window draws the row and offers nothing, and so does one
        // whose session can't be proved or reached.
        let offers = self.data.quick_sessions.chats.listed(chat);
        let away = offers.is_none_or(|chat| self.quick_chat_is_shut(chat));
        chat::live::outgoing(
            sent,
            (behind.as_ref(), waits_for),
            SESSION,
            outbox::Computers {
                moved_to: None,
                serving: None,
            },
            away,
            self.model.now,
            &self.clock,
        )
    }

    /// Whether nothing can be written to this quick session now: there is no way
    /// to it, or every window that shows it only looks.
    fn quick_chat_is_shut(&self, chat: &QuickChatKey) -> bool {
        self.data.quick_sessions.chats.held_route(chat).is_none()
            || !self
                .windows
                .ids()
                .into_iter()
                .any(|window| crate::source::quick_sessions::chats::writes_in(self, window, chat))
    }

    /// What a line in the chat of `subject` calls the computer that serves it.
    fn chat_served_by(&self, subject: &Subject) -> String {
        match subject {
            Subject::Alfonso(agent) => self.data.serving_label(agent).to_owned(),
            Subject::Quick(_) => {
                let chat = subject.quick_chat().expect("it is a quick session's");
                crate::source::quick_sessions::chats::serving(&self.data, chat)
            }
            _ => alfonso_core::wire::transcript::computer_label(None, false).to_owned(),
        }
    }

    /// The clock that words appear by.
    pub(super) fn reveal_clock(&self) -> Instant {
        #[cfg(test)]
        if let Some(at) = self.test_reveal_at {
            return at;
        }
        Instant::now()
    }

    /// Takes the pass that every screen draws from.
    pub(super) fn pass_chat_screens(
        &mut self,
        chats: &[OnScreen],
    ) -> (alfonso_chat::list::screens::Passed, bool) {
        let at = self.app_clock_ms();
        let clock = self.reveal_clock();
        let computers: Vec<String> = chats
            .iter()
            .map(|on| self.chat_served_by(&on.subject))
            .collect();
        let mut screens = std::mem::take(&mut self.data.chat_drawn);
        let data = &self.data;
        let here: Vec<Here<'_>> = chats
            .iter()
            .zip(computers)
            .filter_map(|(OnScreen { of, .. }, computer)| {
                let chat = &of.chat;
                Some(Here {
                    of,
                    kept: self.chats_beside.by.get(of)?,
                    names: ShownBy::peek(&self.model),
                    calls: Shown::peek(&data.ask_calls),
                    waiting: &self.chats_beside.waiting.0,
                    marks: data
                        .chat_marks(chat)
                        .map(|marks| (marks.states, marks.session)),
                    views: &data.call_cache,
                    computer,
                    clock: (at, self.model.now),
                    asked: RefCell::default(),
                    countdown: RefCell::default(),
                    due: Cell::new(None),
                })
            })
            .collect();
        let lists: &Lists = ShownBy::peek(&data.chat_lists);
        let mut passed = screens.pass(
            lists.chats(),
            |of| {
                let here = here.iter().find(|here| here.of == of)?;
                Some(here as &dyn Beside)
            },
            clock,
        );
        let mut said = Vec::new();
        for here in here {
            let (countdown, asked) = (here.countdown.into_inner(), here.asked.into_inner());
            passed.due = passed.due.into_iter().chain(here.due.get()).min();
            said.push((here.of.clone(), countdown, asked));
        }
        self.data.chat_drawn = screens;
        let mut counted = false;
        for (of, countdown, asked) in said {
            counted |= self.chats_beside.count_down(&of, countdown);
            if let Some(kept) = self.chats_beside.by.get_mut(&of) {
                kept.asks.extend(asked);
            }
        }
        (passed, counted)
    }

    /// Words the line at the end of each of `chats`, from the state the pass
    /// has just taken.
    pub(super) fn word_chat_lines(&mut self, chats: &[OnScreen]) {
        let sampled = match self.live.is_some() {
            true => *Shown::peek(&self.arrival_clock),
            false => self.clock.now(),
        };
        for OnScreen { of, subject } in chats {
            let chat = &of.chat;
            let Some(now) = self.data.chat_drawn.now(chat) else {
                continue;
            };
            let (in_turn, intake) = (now.in_turn(), now.intake);
            // Since when the fleet's row says that the Fonso works, which may know
            // of a turn before the chat does. A quick session has no such row.
            let known = match subject {
                Subject::Alfonso(agent) => self
                    .model
                    .agent(agent)
                    .map(|fonso| (fonso.state, fonso.since, &*self.data.outbox)),
                Subject::Quick(_) => {
                    let sent = &*self.data.quick_sessions.chats.sent;
                    Some((alfonso_core::model::AgentState::Idle, 0, sent))
                }
                _ => None,
            };
            let held = self.data.held_chat_list(chat).map(|follow| follow.held());
            let sent_version = match subject {
                Subject::Quick(_) => Shown::version(&self.data.quick_sessions.chats.sent),
                _ => Shown::version(&self.data.outbox),
            };
            let works_since = self.chats_beside.by.get(of);
            let works_since = works_since.and_then(|kept| kept.works_since);
            let mut looked = false;
            let works = known
                .zip(held)
                .filter(|_| in_turn)
                .map(|((state, since, sent), held)| {
                    let from = WorksFrom {
                        whole: self.data.chat_drawn.last_whole(of),
                        idle: now.idle_observed_at(),
                        outbox: sent_version,
                        state,
                        since,
                    };
                    let known = works_since.filter(|(was, _)| *was == from);
                    known.unwrap_or_else(|| {
                        looked = true;
                        let now = working_since((held, now), state, since, sent, chat);
                        (from, now)
                    })
                });
            let since = works.and_then(|(_, since)| since);
            let elapsed = since.map_or_else(String::new, |since| {
                chat::fold::lasted(sampled.saturating_sub(since).max(0))
            });
            // Only a pane that hides the work names it in this line.
            let names = in_turn
                && match subject {
                    Subject::Alfonso(agent) => self.some_chat_pane_hides_work(agent),
                    Subject::Quick(_) => self.quick_chat_hides_work(subject),
                    _ => false,
                };
            let running = now.running().filter(|_| names);
            let dialogs = || running::dialogs_on(&self.windows, chat);
            let kept = self.chats_beside.by.get(of);
            let is_same = kept
                .and_then(|kept| kept.doing_from.as_ref())
                .is_some_and(|from| from.hold(chat, running, &self.data.call_cache, dialogs));
            let worked = kept.filter(|_| !is_same).map(|kept| {
                let open: Vec<_> = running.iter().flat_map(|_| dialogs()).collect();
                let cache = &self.data.call_cache;
                let row = running.and_then(|_| now.doing(&kept.setting, &NoAnswers));
                let doing = row.unwrap_or_else(|| {
                    let displays = open.iter().map(|(_, _, display)| *display);
                    running::words(chat, now, running, cache, displays)
                });
                (doing, Inputs::of(chat, running, cache, &open))
            });
            let Some(kept) = self.chats_beside.by.get_mut(of) else {
                continue;
            };
            #[cfg(test)]
            {
                kept.looked_since += usize::from(looked);
            }
            #[cfg(not(test))]
            let _ = looked;
            (kept.elapsed, kept.works_since) = (elapsed, works);
            kept.shows |= !intake && self.data.chat_drawn.things(of).next().is_some();
            if let Some((doing, from)) = worked {
                kept.doing = doing;
                kept.doing_from = Some(from);
            }
            gather(kept, of, &self.data.chat_drawn, &self.data.call_cache);
        }
    }
}

/// Notes which views the calls of a chat name, and which stored messages its
/// rows show.
fn gather(kept: &mut ChatBeside, of: &Reading, screens: &Screens, cache: &Cache) {
    let number = screens.newest_number(of);
    if kept.gathered == number {
        return;
    }
    kept.gathered = number;
    let mut messages: Vec<&str> = Vec::new();
    let mut named = HashSet::new();
    for part in screens.parts(of) {
        if let Some(message) = part.origin.as_deref()
            && named.insert(message)
        {
            messages.push(message);
        }
        if let Thing::Entry(entry) = &part.what
            && let Entry::Call(call) = &**entry
            && let Some(pinned) = &call.pinned
            && !kept.views.contains_key(&pinned.pin)
        {
            let revision = cache.summary(&of.chat, &pinned.pin).map(|(at, _)| at);
            kept.views.insert(pinned.pin.clone(), revision);
        }
    }
    kept.messages = messages.into_iter().map(str::to_owned).collect();
}

/// The words of a running call's own row hang on nothing beside it.
struct NoAnswers;

impl Outside for NoAnswers {
    fn name(&self, _: &str) -> Option<String> {
        None
    }

    fn standing(&self, _: &str) -> Standing {
        Standing::Checking
    }

    fn mark(&self, _: &str) -> Option<&MessageState> {
        None
    }

    fn summary(&self, _: &str) -> Option<&Value> {
        None
    }
}
