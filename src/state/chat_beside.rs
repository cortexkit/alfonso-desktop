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
use alfonso_chat::list::shared::{Held, Kind, State, View};
use alfonso_chat::list::shown::Unsent;
use alfonso_chat::list::thing::{Outside, SentHere, Setting};
use alfonso_chat::rows::steps::Thing;
use alfonso_core::model::AgentState;
use alfonso_core::panes::call_dialog::cache::Cache;
use alfonso_core::panes::chat_working::working_since;
use alfonso_core::panes::moved_away;
use alfonso_core::wire::ask_calls::AskCalls;
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::map_states::MapStates;
use alfonso_core::wire::model_names::{ModelName, Names};
use alfonso_core::wire::outbox;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{Key, Naming, QueuedSend, Whose};
use serde_json::Value;

use super::App;
use crate::chat;
use crate::chat::items::{Entry, Item, Sending, SendingKind};
use crate::chat::pane::Titles;
use crate::chat::ring::Controls;
use crate::chat::subject::Subject;
use crate::shown::{Shown, ShownBy};

mod listed_retry;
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
    /// What a sentence calls the computer that serves the chat, where the app
    /// knows which one it is.
    computer: Option<String>,
    /// The person's messages to it that this app holds, in the order they were
    /// sent, for the end of the chat.
    unsent: Vec<Unsent>,
    /// What this app says under each of them, and under those it couldn't
    /// delete, by the message's name.
    sent: HashMap<String, SentHere>,
    listed_reset_wakes: HashMap<String, i64>,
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
    /// Since when the turn runs, and what that was found from.
    works_since: Option<(WorksFrom, Option<i64>)>,
    /// How often it was looked for.
    #[cfg(test)]
    pub(crate) looked_since: usize,
    /// What the turn's newest step does, for a line that stands for the work.
    /// It stays while the model thinks again, until the next step begins.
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

impl ChatBeside {
    /// Since when the turn runs, in Unix milliseconds. None while none does, and
    /// when nobody knows.
    pub(crate) fn since(&self) -> Option<i64> {
        self.works_since.and_then(|(_, since)| since)
    }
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
    models: u64,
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
    data: &'a crate::source::Data,
    names: &'a alfonso_core::model::Model,
    calls: &'a AskCalls,
    waiting: &'a HashSet<String>,
    marks: Option<(&'a MapStates, SessionRef)>,
    views: &'a Cache,
    /// The names of models that are held.
    models: &'a Names,
    /// What the computer that serves the chat is called.
    computer: String,
    /// Whether that is the computer this app runs on.
    served_here: bool,
    /// The app's clock now, and the one that moves once a minute.
    clock: (i64, i64),
    /// The asks that rows asked about in this pass.
    asked: RefCell<BTreeSet<String>>,
    /// The asks that are over, as the calls that filed them said in this pass.
    over: RefCell<BTreeSet<String>>,
    /// The words of a wait that counts down, and when they change.
    pub countdown: RefCell<String>,
    pub due: Cell<Option<Duration>>,
    listed_reset_wakes: RefCell<HashMap<String, i64>>,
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
        self.calls.standing(ask).unwrap_or(Standing::Checking)
    }

    fn over(&self, ask: &str) {
        self.over.borrow_mut().insert(ask.to_owned());
    }

    fn mark(&self, message: &str) -> Option<&MessageState> {
        let (states, session) = self.marks.as_ref()?;
        states.state(session, message)
    }

    fn summary(&self, pin: &str) -> Option<&Value> {
        self.views.summary(&self.of.chat, pin)?.1
    }

    fn sent(&self, message: &str) -> Option<SentHere> {
        self.kept
            .sent
            .get(message)
            .cloned()
            .or_else(|| listed_retry::standing(self, message))
    }

    fn model(&self, id: &str) -> Option<ModelName> {
        self.models.get(id).cloned().flatten()
    }

    fn computer(&self) -> Option<String> {
        self.kept.computer.clone()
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
            let line = run.retry_at(heard.unwrap_or(app), app, self.kept.setting.language);
            line.map(|(line, next)| (line, next.filter(|_| heard.is_some())))
        } else if let Some(reset) = run.account_limit_reset() {
            let line = run.ending(app, zone, self.kept.setting.language);
            line.map(|line| (line, reset.next_wake(app, zone)))
        } else if let Some(limit) = run.spend_limit_paused() {
            let next = alfonso_core::panes::spending::pause::next_change(&limit, app, zone);
            // The app reads this computer's vault only, and another computer
            // can have another key under the same id.
            let saved = |id: &str| {
                self.served_here
                    .then(|| self.data.sign_in_name(id))
                    .flatten()
            };
            let line = run.ending_saved(
                app,
                zone,
                &self.computer,
                Naming {
                    whose: self.kept.setting.whose,
                    ..Naming::default()
                },
                &saved,
                self.kept.setting.language,
            );
            line.map(|line| (line, next))
        } else if run.at_spend_check() {
            // The minute starts when the check began, not when this window
            // opened. Use the same clock to choose the text and its next wake.
            let next = run.spend_check_next_change(app);
            run.ending(app, zone, self.kept.setting.language)
                .map(|line| (line, next))
        } else {
            let naming = Naming {
                whose: self.kept.setting.whose,
                computer: self.kept.computer.as_deref(),
                models: Some(self.models),
            };
            let line = chat::live::run_ending_named(
                run,
                minute,
                zone,
                &self.computer,
                naming,
                self.kept.setting.language,
            );
            return line.map(|line| Arc::new(Item::Line(line)));
        };
        let (mut line, next) = timed?;
        self.due.set(next.map(|next| {
            let wait = u64::try_from(next.saturating_sub(app)).unwrap_or(0);
            Duration::from_millis(wait)
        }));
        *self.countdown.borrow_mut() = std::mem::take(&mut line.words);
        let line = chat::live::ending_line(run, line, true, self.kept.setting.language);
        Some(Arc::new(Item::Line(line)))
    }
}

/// `item`, the row of `sent`, for a Fonso whose chat can't be read where it
/// lives now (`gone`). A message the app still holds for that computer says
/// what it waits for. One that was taken and stood in line (`queued`) says no
/// more than that it did when the chat was last read. How any other message
/// ended is known and stays.
pub(super) fn as_last_known(
    gone: &moved_away::MovedAway,
    sent: &outbox::Sent,
    queued: bool,
    mut item: Item,
) -> Item {
    let Item::User(user) = &mut item else {
        return item;
    };
    let Some(sending) = &mut user.sending else {
        return item;
    };
    // When the location is unknown, the old pairing cannot tell us where
    // the message will go. Leave the destination out of the wait.
    let waiting_for_location = gone.why == moved_away::Why::Unconfirmed;
    let goes_there = sent.computer.is_some() && sent.computer == gone.row;
    let joins_a_turn = sent.state == outbox::SendState::Taken
        && (sent.into_turn || matches!(sent.promote, outbox::Promote::Moving(_)));
    // A refusal keeps its reason, and until when the app goes on trying.
    if sent.waits().is_some() && (waiting_for_location || goes_there) && sending.reason.is_none() {
        sending.text = gone.message_waits();
    } else if queued || joins_a_turn {
        sending.text = moved_away::WAS_QUEUED.into();
    }
    item
}

/// Has every message that waited in `held` when the chat was last read say no
/// more than that: its turn may be long over. A message that this app sent says
/// it in words of its own ([`as_last_known`]).
fn last_seen_waiting(held: &Held, standings: &mut HashMap<String, SentHere>) {
    let runs = held.runs(View::Full);
    let entries = runs.iter().flat_map(|run| &run.entries);
    for entry in entries.filter(|one| one.kind == Kind::Person && one.state == State::Waiting) {
        let here = standings.entry(entry.id.clone()).or_default();
        here.standing = Some(Sending {
            kind: SendingKind::Floating,
            text: moved_away::WAS_QUEUED.into(),
            reason: None,
            actions: Vec::new(),
            press: None,
            tip: None,
        });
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
        withdrawal: None,
    })
}

impl App {
    /// Brings what stands beside each of `chats` up to date, and tells the
    /// screens what they have to ask again. Once in every poll, before the pass.
    pub(super) fn refresh_chat_beside(&mut self, chats: &[OnScreen]) -> Option<Duration> {
        let mut reset_due = None;
        for OnScreen { of, subject } in chats {
            let chat = &of.chat;
            let setting = self.chat_setting(chat, subject);
            let computer = self.chat_computer(subject);
            let (unsent, sent) = match subject {
                Subject::Alfonso(agent) => {
                    let sent = self.data.outbox.for_agent(agent).collect();
                    self.chat_unsent(chat, agent, sent, &mut reset_due)
                }
                Subject::Quick(_) => {
                    let sent = self.data.quick_sessions.chats.sent.for_agent(subject.key());
                    self.chat_unsent(chat, subject.key(), sent.collect(), &mut reset_due)
                }
                _ => Default::default(),
            };
            let beside = &mut self.chats_beside.by;
            let kept = beside.entry(of.clone()).or_insert_with(|| ChatBeside {
                subject: subject.clone(),
                setting: setting.clone(),
                computer: computer.clone(),
                unsent: Vec::new(),
                sent: HashMap::new(),
                listed_reset_wakes: HashMap::new(),
                asks: BTreeSet::new(),
                told: Versions::default(),
                views: HashMap::new(),
                messages: Vec::new(),
                gathered: 0,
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
            let is_elsewhere = kept.computer != computer;
            kept.computer = computer;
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
            if is_elsewhere {
                let news = Heard::Any(vec![About::Computer]);
                self.data.chat_drawn.heard(of, &news);
            }
        }
        self.tell_chat_screens();
        reset_due
    }

    /// Tells every chat that was on a screen what it was made with and is
    /// another now, whether or not a screen shows it at the moment.
    fn tell_chat_screens(&mut self) {
        let waiting = self.chats_beside.waiting.1;
        let asks = (Shown::version(&self.data.ask_calls), waiting);
        let names = ShownBy::version(&self.model);
        let views = self.data.call_cache.revision();
        let models = Shown::version(&self.data.model_names);
        for (of, kept) in &mut self.chats_beside.by {
            let chat = &of.chat;
            let marks = self.data.chat_marks(chat).map(|marks| marks.revision);
            let now = Versions {
                names,
                asks,
                marks,
                views,
                models,
            };
            let then = std::mem::replace(&mut kept.told, now);
            let about = [
                (About::Name, then.names != now.names),
                (About::Standing, then.asks != now.asks),
                (About::Mark, then.marks != now.marks),
                (About::Model, then.models != now.models),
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

    pub(crate) fn chat_setting(&self, chat: &Key, subject: &Subject) -> Setting {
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
            language: sentences::Language::English,
            addressee: names.addressee,
            whose: match subject {
                Subject::Quick(_) => Whose::Session,
                _ => Whose::Fonso,
            },
            waits_for: match subject {
                Subject::Quick(_) => "the session".to_owned(),
                _ => name.clone(),
            },
            takes_back: match subject {
                Subject::Alfonso(_) => true,
                Subject::Quick(_) => subject
                    .quick_chat()
                    .is_some_and(|key| !self.quick_chat_is_shut(key)),
                _ => false,
            },
            retries_unsent: matches!(subject, Subject::Alfonso(agent)
                if super::chat_writes::offers_listed_retry(&self.data, agent, chat)),
            withdraws_waiting: match subject {
                Subject::Alfonso(agent) => !self.data.out_of_hand(agent),
                Subject::Quick(_) => subject
                    .quick_chat()
                    .is_some_and(|key| !self.quick_chat_is_shut(key)),
                _ => false,
            } && self.data.held_chat_list(chat).is_some_and(|list| {
                list.refused().is_none()
                    && list.held().chat().is_some_and(|row| {
                        row.content
                            .get("sender")
                            .and_then(|sender| sender.get("takeBack"))
                            .and_then(Value::as_bool)
                            == Some(true)
                    })
            }),
            ask_to: names.ask_to,
            ask_cards: writes,
            call_cards: writes,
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
                .unwrap_or_else(|| self.app_clock_ms()),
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
        reset_due: &mut Option<Duration>,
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
        self.withdrawals.standings(chat, &mut standings);
        if let Some(held) = held.filter(|_| self.data.moved_away(agent).is_some()) {
            last_seen_waiting(held, &mut standings);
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
            .filter_map(|sent| {
                // A local outbox caption is not timed by the shared list.
                // Wake the chat display at a change of wording, not the sender.
                if let Some(reset) = sent.account_reset() {
                    reset_wake(reset_due, reset, self.clock.now(), self.zone());
                }
                let item = match alfonso_core::wire::quick_chat::listed_computer(chat) {
                    Some(_) => self.quick_sent_row(chat, held, sent, reset_due),
                    None => self.sent_row(chat, agent, held, sent, reset_due),
                };
                if sent.is_listed_retry() {
                    // This device has no content for a second outgoing row.
                    // Keep the original contents and show only the retry's status.
                    if let Some(old) = sent.replacing()
                        && held.is_some_and(|list| list.entry(old).is_some())
                        && let Some(mut standing) = standing_of(&item)
                    {
                        if let Some(sending) = &mut standing.standing {
                            let can_retry = super::chat_writes::can_send_listed(
                                &self.data,
                                agent,
                                chat,
                                old,
                                self.clock.now(),
                            );
                            sending.actions.retain(|action| {
                                can_retry && action.does == Some(chat::items::Does::TryAgain)
                            });
                            if !can_retry {
                                sending.press = None;
                                sending.tip = None;
                            }
                        }
                        standings.insert(old.to_owned(), standing);
                    }
                    return None;
                }
                if let Some(mut standing) = standing_of(&item) {
                    // Chat Views withdraws the refusal and lists its replacement
                    // together. Until then keep a single row at the original place.
                    if let Some(old) = sent.replacing()
                        && matches!(
                            sent.state,
                            outbox::SendState::Sending
                                | outbox::SendState::Held
                                | outbox::SendState::Taken
                        )
                        && held.is_some_and(|list| {
                            list.entry(&sent.id).is_none()
                                && list.entry(old).is_some_and(|entry| {
                                    entry.kind == Kind::Person && entry.state == State::Refused
                                })
                        })
                    {
                        standings.insert(old.to_owned(), standing);
                        return None;
                    }
                    let why = self.data.chat_not_deleted.get(&sent.id);
                    standing.not_deleted = why.cloned();
                    standing.withdrawal = self.withdrawals.standing(chat, sent);
                    standings.insert(sent.id.clone(), standing);
                }
                Some(Unsent {
                    id: sent.id.clone(),
                    item: Arc::new(item),
                })
            })
            .collect();
        (unsent, standings)
    }

    /// One message this app sent, as the chat shows it.
    fn sent_row(
        &self,
        chat: &Key,
        agent: &str,
        held: Option<&Held>,
        sent: &outbox::Sent,
        reset_due: &mut Option<Duration>,
    ) -> Item {
        let name = self.model.agent(agent).map(|agent| agent.name.as_str());
        let name = name.unwrap_or("This Fonso");
        let same =
            self.data.sent_computer(sent) && (&sent.harness, &sent.session) == (&chat.0, &chat.1);
        let entry = held.filter(|_| same).and_then(|held| held.entry(&sent.id));
        let gone = self.data.moved_away(agent);
        let now = self.data.chat_now(chat).filter(|_| same);
        let waits = !sent.steer && sent.state == outbox::SendState::Taken;
        let behind = now
            .filter(|now| waits && now.in_turn())
            .map(|now| outbox::Behind {
                name: name.to_owned(),
                send_now: now.promotable_ids(entry.into_iter()).next().is_some(),
            });
        let waits_for = self.queued_words(entry, name, reset_due);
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
        let within = alfonso_core::wire::transcript::computer_within(
            serving.as_deref(),
            sent.computer.is_some(),
            sentences::Language::English,
        );
        let blocked = (sent.quota_refused()
            || sent.replacing().is_some()
            || entry.is_some_and(|entry| entry.state == State::Refused))
            && super::chat_writes::guarded_retry(&self.data, agent, chat, &sent.id).is_err();
        let item = chat::live::outgoing(
            sent,
            (behind.as_ref(), waits_for.as_ref()),
            name,
            outbox::Computers {
                moved_to: chat::files::target(&self.data, agent).elsewhere.as_deref(),
                serving: serving.as_deref(),
                naming: self.data.naming(&within),
            },
            self.data.waiting_to_write(agent)
                || moved
                || lost
                || elsewhere
                || blocked
                || gone.is_some(),
            self.model.now,
            &self.clock,
        );
        let queued = behind.is_some() || waits_for.is_some();
        let item = match gone {
            Some(gone) => as_last_known(gone, sent, queued, item),
            None => item,
        };
        let item = self.data.with_changed_runner(sent, item);
        chat::needs_program::shown(sent, &self.data.harness_programs, serving.as_deref(), item)
    }

    /// The same for a quick session, where a new press can only use that
    /// session's own route.
    fn quick_sent_row(
        &self,
        chat: &Key,
        held: Option<&Held>,
        sent: &outbox::Sent,
        reset_due: &mut Option<Duration>,
    ) -> Item {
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
        let waits_for = self.queued_words(entry, SESSION, reset_due);
        // A script's window draws the row and offers nothing, and so does one
        // whose session can't be proved or reached.
        let offers = self.data.quick_sessions.chats.listed(chat);
        let away = offers.is_none_or(|chat| self.quick_chat_is_shut(chat));
        let computer = offers.and_then(|chat| {
            crate::source::quick_sessions::chats::serving_within(&self.data, chat)
        });
        use crate::source::quick_sessions::chats::sent as quick;
        use chat::items::Does;

        let mut item = chat::live::outgoing(
            sent,
            (behind.as_ref(), waits_for.as_ref()),
            SESSION,
            outbox::Computers {
                moved_to: None,
                serving: None,
                naming: Naming {
                    whose: Whose::Session,
                    computer: computer.as_deref(),
                    models: Some(Shown::peek(&self.data.model_names)),
                },
            },
            away,
            self.model.now,
            &self.clock,
        );
        if let Item::User(user) = &mut item
            && let Some(sending) = &mut user.sending
        {
            quick::keep_actions(sending, |does| {
                quick::supports(does)
                    && match does {
                        Does::TryAgain => {
                            offers.is_some_and(|chat| quick::retry_plan(self, chat, sent).is_ok())
                        }
                        Does::ChooseModel => offers.is_some_and(|chat| {
                            self.windows.ids().into_iter().any(|window| {
                                self.quick_chat_of(window, &sent.agent).as_ref() == Some(chat)
                                    && crate::chat::pane::quick_model_picker(self, window)
                            })
                        }),
                        Does::Edit => entry.is_none_or(|entry| entry.state == State::Refused),
                        Does::Delete | Does::Discard => entry.is_none_or(|entry| {
                            matches!(entry.state, State::Refused | State::Unknown)
                        }),
                        _ => true,
                    }
            });
        }
        item
    }

    fn queued_words(
        &self,
        entry: Option<&alfonso_chat::list::shared::Entry>,
        name: &str,
        reset_due: &mut Option<Duration>,
    ) -> Option<alfonso_core::wire::transcript::Waits> {
        let entry =
            entry.filter(|entry| entry.kind == Kind::Person && entry.state == State::Waiting)?;
        let sent = QueuedSend::of_entry(entry)?;
        let zone = self.zone();
        let now = sent.account_limit_reset().map_or(self.model.now, |reset| {
            let now = self.clock.now();
            reset_wake(reset_due, reset, now, zone);
            now
        });
        sent.waits(name, now, zone, sentences::Language::English)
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
            _ => alfonso_core::wire::transcript::computer_label(
                None,
                false,
                sentences::Language::English,
            ),
        }
    }

    /// Whether this computer serves the chat of `subject`. False for a worker
    /// or a run, because nothing says which computer has it.
    fn serves_here(&self, subject: &Subject) -> bool {
        use crate::source::stats_reads::quick_place;
        use alfonso_core::panes::stats::reads::Place;

        match subject {
            Subject::Alfonso(agent) => !self.data.elsewhere(agent),
            Subject::Quick(_) => (subject.quick_chat())
                .is_some_and(|chat| quick_place(&self.data, chat) == Some(Place::Here)),
            _ => false,
        }
    }

    /// What a sentence in that chat calls the same computer. Nothing says which
    /// one has the chat of a worker or a run.
    fn chat_computer(&self, subject: &Subject) -> Option<String> {
        match subject {
            Subject::Alfonso(agent) => self.data.serving_within(agent),
            Subject::Quick(_) => {
                let chat = subject.quick_chat()?;
                crate::source::quick_sessions::chats::serving_within(&self.data, chat)
            }
            _ => None,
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
        let computers: Vec<(String, bool)> = chats
            .iter()
            .map(|on| {
                let subject = &on.subject;
                (self.chat_served_by(subject), self.serves_here(subject))
            })
            .collect();
        let mut screens = std::mem::take(&mut self.data.chat_drawn);
        for on in chats {
            if let Some(kept) = self.chats_beside.by.get_mut(&on.of) {
                let mut due = Vec::new();
                kept.listed_reset_wakes.retain(|id, when| {
                    if *when > at {
                        return true;
                    }
                    due.push(id.clone());
                    false
                });
                if !due.is_empty() {
                    screens.heard(&on.of, &Heard::Of(About::Sent, due));
                }
            }
        }
        let data = &self.data;
        let here: Vec<Here<'_>> = chats
            .iter()
            .zip(computers)
            .filter_map(|(OnScreen { of, .. }, (computer, served_here))| {
                let chat = &of.chat;
                Some(Here {
                    of,
                    kept: self.chats_beside.by.get(of)?,
                    data,
                    names: ShownBy::peek(&self.model),
                    calls: Shown::peek(&data.ask_calls),
                    waiting: &self.chats_beside.waiting.0,
                    marks: data
                        .chat_marks(chat)
                        .map(|marks| (marks.states, marks.session)),
                    views: &data.call_cache,
                    models: Shown::peek(&data.model_names),
                    computer,
                    served_here,
                    clock: (at, self.model.now),
                    asked: RefCell::default(),
                    over: RefCell::default(),
                    countdown: RefCell::default(),
                    due: Cell::new(None),
                    listed_reset_wakes: RefCell::default(),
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
        let mut over = BTreeSet::new();
        for here in here {
            let (countdown, asked) = (here.countdown.into_inner(), here.asked.into_inner());
            over.extend(here.over.into_inner());
            passed.due = passed.due.into_iter().chain(here.due.get()).min();
            said.push((
                here.of.clone(),
                countdown,
                asked,
                here.listed_reset_wakes.into_inner(),
            ));
        }
        self.data.chat_drawn = screens;
        if Shown::peek(&self.data.ask_calls).is_news(over.iter()) {
            self.data.ask_calls.over(&over);
        }
        let mut counted = false;
        for (of, countdown, asked, wakes) in said {
            counted |= self.chats_beside.count_down(&of, countdown);
            if let Some(kept) = self.chats_beside.by.get_mut(&of) {
                kept.asks.extend(asked);
                kept.listed_reset_wakes.extend(wakes);
                if let Some(when) = kept.listed_reset_wakes.values().min() {
                    let wake = Duration::from_millis(when.saturating_sub(at).max(1) as u64);
                    passed.due = passed.due.into_iter().chain(Some(wake)).min();
                }
            }
        }
        (passed, counted)
    }

    /// Finds what the line at the end of each of `chats` says, from the state the
    /// pass has just taken. For how long the turn has run isn't among it: that
    /// goes on while nothing comes in ([`super::running_calls`]).
    pub(super) fn word_chat_lines(&mut self, chats: &[OnScreen]) {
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
            // Only a pane that hides the work names it in this line.
            let names = !intake
                && match subject {
                    Subject::Alfonso(agent) => self.some_chat_pane_hides_work(agent),
                    Subject::Quick(_) => self.quick_chat_hides_work(subject),
                    _ => false,
                };
            let step = now.newest_step().filter(|_| names && now.calls_run());
            let Some(kept) = self.chats_beside.by.get_mut(of) else {
                continue;
            };
            #[cfg(test)]
            {
                kept.looked_since += usize::from(looked);
            }
            #[cfg(not(test))]
            let _ = looked;
            kept.works_since = works;
            kept.shows |= !intake && self.data.chat_drawn.things(of).next().is_some();
            gather(kept, of, &self.data.chat_drawn, &self.data.call_cache);
            let dialogs = || running::dialogs_on(&self.windows, chat);
            let is_same = kept
                .doing_from
                .as_ref()
                .is_some_and(|from| from.hold(chat, step, &self.data.call_cache, dialogs));
            if !is_same {
                let open: Vec<_> = step.iter().flat_map(|_| dialogs()).collect();
                let cache = &self.data.call_cache;
                let named = StepNames(ShownBy::peek(&self.model));
                let row = step.and_then(|_| now.doing(&kept.setting, &named));
                let doing = row.unwrap_or_else(|| {
                    let displays = open.iter().map(|(_, _, display)| *display);
                    running::words(chat, now, step, cache, displays)
                });
                kept.doing = doing;
                kept.doing_from = Some(Inputs::of(chat, step, cache, &open));
            }
        }
    }
}

/// Notes which views the calls of a chat name, and which stored messages its
/// rows show.
fn reset_wake(
    due: &mut Option<Duration>,
    reset: alfonso_core::wire::transcript::AccountLimitReset,
    now: i64,
    zone: alfonso_core::clock::Zone,
) {
    if let Some(next) = reset.next_wake(now, zone) {
        let next = Duration::from_millis(next.saturating_sub(now) as u64);
        *due = Some(due.map_or(next, |other| other.min(next)));
    }
}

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

/// The words of a step hang on nothing beside its call but the name of the
/// Fonso it writes to or asks.
struct StepNames<'a>(&'a alfonso_core::model::Model);

impl Outside for StepNames<'_> {
    fn name(&self, agent: &str) -> Option<String> {
        self.0.agent(agent).map(|agent| agent.name.clone())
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
