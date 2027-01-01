//! Chats held without a connection, for samples and tests.
//!
//! What a [`Sample`] tells of a chat goes through [`Chats`], where the watch of
//! a real one would hand it in, so everything that draws from the list or reads
//! it finds the chat as it would find any other. Nothing is asked anywhere and
//! nothing is written to disk.

use alfonso_chat::list::follow::Of;
use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::Answer;

use super::*;

/// Shows a sample for as long as it is told something. The windows' own
/// screens are numbered from one.
const SCREEN: Screen = Screen(u64::MAX);

impl Data {
    /// Holds `chat` from now on as `sample` has it, in place of what was held of
    /// it before.
    #[track_caller]
    pub(crate) fn hold_chat_list(&mut self, chat: &Key, sample: &Sample) {
        self.hold_chat_as(chat, &sample.opening(), crate::state::now_ms());
    }

    /// [`Self::hold_chat_list`], heard at `at`, in Unix milliseconds: a wait of
    /// the Fonso's counts from then.
    #[track_caller]
    pub(crate) fn hold_chat_list_at(&mut self, chat: &Key, sample: &Sample, at: i64) {
        ShownBy::quiet(&mut self.chat_lists).sample_at = Some(at);
        self.hold_chat_as(chat, &sample.opening(), at);
    }

    /// The next answers of samples are heard at `at`, in Unix milliseconds.
    #[cfg(test)]
    pub(crate) fn hear_samples_at(&mut self, at: i64) {
        ShownBy::quiet(&mut self.chat_lists).sample_at = Some(at);
    }

    /// The chat can't be read, for this reason.
    pub(crate) fn refuse_chat_list(&mut self, chat: &Key, why: Failure) {
        // A screen that shows the chat has a watch open, and a refusal holds for as
        // long as it does.
        let lists = ShownBy::peek(&self.chat_lists);
        let is_watched = lists.screens.iter().any(|(_, shown, _)| shown == chat);
        if !is_watched || !lists.samples.contains_key(chat) {
            let screens = lists.screens.clone();
            self.watch_sample(chat, View::Full);
            // Those screens show it from before the refusal. If they began to only
            // at the next poll, that would ask for the chat again.
            self.show_sample_lists(&screens);
        }
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let watch = lists.samples[chat];
        let now = lists.clock.now();
        let steps = lists.chats.handle(chat, Event::Ended(watch, Err(why)), now);
        self.take_sample_steps(steps);
    }

    /// A temporary refusal is silent until the watch opened after the
    /// first pause fails too. Have both watches answer at the times the
    /// follower asks, without delaying the screenshot for a real timer.
    pub(crate) fn repeated_chat_refusal(&mut self, chat: &Key, why: Failure) {
        self.watch_sample(chat, View::Full);
        self.show_sample_lists(&[(
            Screen(u64::MAX - 1),
            chat.clone(),
            Sees {
                view: View::Full,
                at_end: true,
                between: None,
            },
        )]);
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let first = lists.samples[chat];
        let now = lists.clock.now();
        let steps = lists
            .chats
            .handle(chat, Event::Ended(first, Err(why.clone())), now);
        let at = steps
            .iter()
            .find(|step| &step.chat == chat)
            .and_then(|step| step.output.wake_at)
            .expect("the watch will be tried again");
        self.take_sample_steps(steps);
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let steps = lists.chats.handle(chat, Event::Tick, at);
        self.take_sample_steps(steps);
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let second = lists.samples[chat];
        assert_ne!(first, second, "a new watch was opened");
        let steps = lists.chats.handle(chat, Event::Ended(second, Err(why)), at);
        self.take_sample_steps(steps);
    }

    /// Holds only the newest `entries` of what `whole` says.
    #[cfg(test)]
    #[track_caller]
    pub(crate) fn hold_chat_end(&mut self, chat: &Key, whole: &Answer, entries: usize) {
        let opening = served(whole, &watch(entries));
        self.hold_chat_as(chat, &opening, crate::state::now_ms());
    }

    #[track_caller]
    pub(crate) fn hold_chat_as(&mut self, chat: &Key, opening: &Answer, at: i64) {
        self.watch_sample(chat, opening.view);
        self.tell_sample_watch_at(chat, opening, at);
    }

    /// Has Entorhinal answer that no session of `agent` is open.
    #[cfg(test)]
    pub(crate) fn hold_no_open_session(&mut self, agent: &str) {
        use alfonso_core::wire::{SnapshotEvent, sessions::Notice};
        let none = Notice::Resync {
            sessions: Some(Vec::new()),
        };
        ShownBy::quiet(&mut self.sessions)
            .agent(agent)
            .apply(SnapshotEvent::Notice(none, Vec::new()));
    }

    /// Has the sample of `chat` stand for the copy kept from when it was last
    /// read, until this is called with false: its watch has answered then.
    #[cfg(test)]
    pub(crate) fn hold_kept_chat(&mut self, chat: &Key, kept: bool) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        if kept {
            lists.kept_only.insert(chat.clone());
        } else {
            lists.kept_only.remove(chat);
        }
    }

    /// Has the follower open a watch of `chat` anew, for a sample to speak on.
    fn watch_sample(&mut self, chat: &Key, view: View) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        lists
            .by
            .entry(chat.clone())
            .or_insert_with(|| Chat::new(None, None));
        let now = lists.clock.now();
        // The windows' screens come back at the next poll. As long as one of them
        // stands in the chat, its list isn't replaced by another at once.
        let shown = std::mem::take(&mut lists.screens);
        let (own, others): (Vec<_>, Vec<_>) = shown.into_iter().partition(|shown| shown.1 == *chat);
        lists.screens = others;
        for (screen, ..) in own {
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let steps = lists.chats.leave(screen, now);
            self.take_sample_steps(steps);
        }
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let sees = Sees {
            view,
            at_end: true,
            between: None,
        };
        let shown = lists.chats.show(SCREEN, chat, sees, || None, now);
        self.take_sample_steps(shown);
        // Another sample is another list, which begins with a watch of its own.
        // With no screen left on the chat, it takes the old one's place at once,
        // also when it goes on above.
        for there in [false, true] {
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let steps = lists.chats.handle(chat, Event::Connection(there), now);
            self.take_sample_steps(steps);
        }
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let left = lists.chats.leave(SCREEN, now);
        self.take_sample_steps(left);
    }

    /// Tells `chat`, which [`Self::hold_chat_list`] holds, what its sample said
    /// next. Every answer of the sample has to be handed in, in its order.
    #[track_caller]
    pub(crate) fn hear_chat_list(&mut self, chat: &Key, answer: &Answer) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let follow = lists.chats.of(chat).expect("the chat is held");
        let view = answer.view;
        // A screen at the top of what is held asks for what is above that.
        let runs = follow.held().runs(view);
        let end = runs.last().expect("the chat's end is held");
        let first = end.entries.first().map(|entry| entry.id.clone());
        let top = first.map(|first| (first.clone(), first));
        let is_read = answer.after.is_none();
        let sees = Sees {
            view,
            at_end: !is_read,
            between: top.filter(|_| is_read),
        };
        let stands = follow.held().resume(view);
        let (log, as_of) = stands.expect("the chat's end is held");
        let nothing_new = Answer::told(log, view, as_of, as_of);
        let watch = lists.samples.get(chat).copied();
        let now = lists.clock.now();
        let shown = lists.chats.show(SCREEN, chat, sees, || None, now);
        self.take_sample_steps(shown);
        if is_read {
            // One of many chats can have lost its watch to the others. It has
            // a new one now, and reads count beside one that has opened.
            if ShownBy::peek(&self.chat_lists).samples.get(chat).copied() != watch {
                self.tell_sample_watch(chat, &nothing_new);
            }
            let above = answer.stretches[0].before.clone().unwrap_or_default();
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let is_it = |waits: &Waiting| {
                let What::Read { of, .. } = &waits.ask.what else {
                    return false;
                };
                waits.chat == *chat && *of == Of::Before(above.clone())
            };
            let at = lists.waiting.iter().position(is_it);
            let at = at.expect("what is held begins right below the older page");
            let ask = lists.waiting.remove(at).ask.id;
            let event = Event::Answer(ask, Ok(bytes(answer)));
            let steps = lists.chats.handle(chat, event, now);
            self.take_sample_steps(steps);
        } else {
            self.tell_sample_watch(chat, answer);
        }
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let left = lists.chats.leave(SCREEN, now);
        self.take_sample_steps(left);
    }

    /// Whether the entries above what is held of `chat` are asked for while the
    /// windows' screens show `screens`, which is what they said in the last poll.
    #[cfg(test)]
    pub(crate) fn asks_above(&mut self, chat: &Key, screens: &[(Screen, Key, Sees)]) -> bool {
        let of_chat = screens.iter().filter(|(_, shown, _)| shown == chat);
        let mut asks = false;
        for (at, (_, _, sees)) in of_chat.enumerate() {
            let screen = Screen(u64::MAX - 1 - at as u64);
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let now = lists.clock.now();
            let shown = lists.chats.show(screen, chat, sees.clone(), || None, now);
            self.take_sample_steps(shown);
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let is_above = |waits: &Waiting| {
                let above = |of: &Of| matches!(of, Of::Before(_));
                waits.chat == *chat && matches!(&waits.ask.what, What::Read { of, .. } if above(of))
            };
            asks |= lists.waiting.iter().any(is_above);
            let left = lists.chats.leave(screen, now);
            self.take_sample_steps(left);
        }
        asks
    }

    /// Says `answer` on the watch of `chat`.
    #[track_caller]
    pub(crate) fn tell_sample_watch(&mut self, chat: &Key, answer: &Answer) {
        let at = ShownBy::peek(&self.chat_lists).sample_at;
        self.tell_sample_watch_at(chat, answer, at.unwrap_or_else(crate::state::now_ms));
    }

    #[track_caller]
    fn tell_sample_watch_at(&mut self, chat: &Key, answer: &Answer, at: i64) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let watch = lists.samples.get(chat).expect("a sample holds the chat");
        let event = Event::Notice(*watch, bytes(answer));
        let now = lists.clock.now();
        let steps = lists.chats.handle(chat, event, now);
        self.take_sample_steps_at(steps, at);
        let held = ShownBy::peek(&self.chat_lists).chats.of(chat);
        let stands = held.and_then(|follow| follow.held().resume(answer.view));
        assert_eq!(
            stands,
            Some((&*answer.log, answer.as_of)),
            "an answer of the sample was left out"
        );
    }

    /// What [`Live::show_chat_lists`] does, for windows without a connection: the
    /// follower hears what they show of the chats that a sample holds. What it
    /// asks for then waits for [`Self::serve_chat_list`].
    pub(crate) fn show_sample_lists(&mut self, screens: &[(Screen, Key, Sees)]) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        if lists.screens == screens {
            return;
        }
        let before = std::mem::replace(&mut lists.screens, screens.to_vec());
        let now = lists.clock.now();
        for (screen, chat, _) in &before {
            let stays = |shown: &&(Screen, Key, Sees)| (shown.0, &shown.1) == (*screen, chat);
            if screens.iter().any(|shown| stays(&shown)) {
                continue;
            }
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let steps = lists.chats.leave(*screen, now);
            self.take_sample_steps(steps);
        }
        for shown in screens {
            let (screen, chat, sees) = shown;
            let lists = ShownBy::quiet(&mut self.chat_lists);
            if before.contains(shown) || lists.chats.of(chat).is_none() {
                continue;
            }
            let steps = lists.chats.show(*screen, chat, sees.clone(), || None, now);
            self.take_sample_steps(steps);
        }
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let gone = |chat: &&Key| lists.chats.of(chat).is_none();
        let gone: Vec<Key> = lists.by.keys().filter(gone).cloned().collect();
        for chat in gone {
            let lists = ShownBy::quiet(&mut self.chat_lists);
            lists.by.remove(&chat);
            lists.finds.remove(&chat);
            ShownBy::forget(&mut self.chat_lists, &chat);
        }
    }

    /// [`Live::find_in_chat_list`] without a connection.
    pub(crate) fn find_in_sample(&mut self, chat: &Key, target: Target) -> FindId {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let id = FindId(lists.next());
        if let Some(record) = lists.by.get_mut(chat) {
            record.finding = Some(id);
            let now = lists.clock.now();
            let steps = lists.chats.handle(chat, Event::Find(target), now);
            self.take_sample_steps(steps);
        }
        id
    }

    /// Does what the follower says as far as that goes without a connection: a
    /// read waits, and a watch is opened by noting its name.
    fn take_sample_steps(&mut self, steps: Vec<Step>) {
        let at = ShownBy::peek(&self.chat_lists).sample_at;
        self.take_sample_steps_at(steps, at.unwrap_or_else(crate::state::now_ms));
    }

    fn take_sample_steps_at(&mut self, steps: Vec<Step>, at: i64) {
        self.chat_drawn.answered(&steps, at);
        for Step { chat, output } in steps {
            let lists = ShownBy::quiet(&mut self.chat_lists);
            for id in output.drop {
                lists.drop_ask(&chat, id);
            }
            for ask in output.asks {
                match ask.what {
                    What::Watch { .. } => _ = lists.samples.insert(chat.clone(), ask.id),
                    What::Read { .. } => {
                        let chat = chat.clone();
                        lists.waiting.push(Waiting {
                            chat,
                            ask,
                            since: Instant::now(),
                        });
                    }
                }
            }
            let found = output.found.is_some();
            let mut draws = false;
            if let Some(record) = lists.by.get_mut(&chat) {
                if output.draw {
                    record.revision += 1;
                    draws = true;
                }
                if let (Some(found), Some(id)) = (output.found, record.finding) {
                    record.found = Some((id, found));
                }
            }
            if draws {
                lists.note_turn(&chat);
                self.follow_refusal(&chat);
            }
            ShownBy::apply_key(&mut self.chat_lists, &chat, |_| output.draw || found);
        }
    }
}

#[cfg(test)]
impl Lists {
    /// Holds no chat any more.
    pub(crate) fn forget_all(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
impl Data {
    /// What the follower asks for in `chat` and nobody has answered yet.
    pub(crate) fn chat_list_asks(&self, chat: &Key) -> Vec<What> {
        let waiting = ShownBy::peek(&self.chat_lists).waiting.iter();
        let own = waiting.filter(|waits| waits.chat == *chat);
        own.map(|waits| waits.ask.what.clone()).collect()
    }

    /// Answers the first read that waits in `chat`, as Chat Views does that has
    /// `whole` of it: the answer a sample opens with. False when none waits.
    pub(crate) fn serve_chat_list(&mut self, chat: &Key, whole: &Answer) -> bool {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let at = lists.waiting.iter().position(|waits| waits.chat == *chat);
        let Some(at) = at else {
            return false;
        };
        let Waiting { ask, .. } = lists.waiting.remove(at);
        let answer = Ok(bytes(&served(whole, &ask.what)));
        let now = lists.clock.now();
        let steps = lists.chats.handle(chat, Event::Answer(ask.id, answer), now);
        self.take_sample_steps(steps);
        true
    }

    /// Says to the first read that waits in `chat` that it can't be answered.
    #[track_caller]
    pub(crate) fn fail_chat_list(&mut self, chat: &Key, why: Failure) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let at = lists.waiting.iter().position(|waits| waits.chat == *chat);
        let ask = lists.waiting.remove(at.expect("a read waits")).ask.id;
        let now = lists.clock.now();
        let steps = lists.chats.handle(chat, Event::Answer(ask, Err(why)), now);
        self.take_sample_steps(steps);
    }

    /// Lets time pass for the lists of a window with a connection. What is due by
    /// then happens in the next poll.
    pub(crate) fn let_chat_lists_time_pass(&mut self, time: Duration) {
        ShownBy::quiet(&mut self.chat_lists).clock.pass(time);
    }

    /// Keeps the sample's watches from aging while a window test drives the
    /// chat. A test can still move the clock with [`Self::let_chat_lists_time_pass`].
    pub(crate) fn pause_chat_list_clock(&mut self) {
        ShownBy::quiet(&mut self.chat_lists).clock.pause();
    }

    /// Forgets all of `chat`, which no screen shows, as when others took its room.
    pub(crate) fn forget_chat_list(&mut self, chat: &Key) {
        ShownBy::quiet(&mut self.chat_lists).chats.forget(chat);
        self.forget_chat_lists();
    }

    /// Opens the watch of `chat`, which the follower has asked for anew, with the
    /// end of `whole`.
    #[track_caller]
    pub(crate) fn open_chat_list_again(&mut self, chat: &Key, whole: &Answer, entries: usize) {
        let answer = served(whole, &watch(entries));
        let lists = ShownBy::quiet(&mut self.chat_lists);
        let watch = *lists.samples.get(chat).expect("the chat has a watch");
        let now = lists.clock.now();
        let event = Event::Notice(watch, bytes(&answer));
        let steps = lists.chats.handle(chat, event, now);
        self.take_sample_steps(steps);
    }

    /// The connection of `chat` goes and comes back, and with it its watch.
    pub(crate) fn reconnect_chat_list(&mut self, chat: &Key) {
        for there in [false, true] {
            let lists = ShownBy::quiet(&mut self.chat_lists);
            let now = lists.clock.now();
            let steps = lists.chats.handle(chat, Event::Connection(there), now);
            self.take_sample_steps(steps);
        }
    }
}

fn watch(entries: usize) -> What {
    What::Watch {
        view: View::Full,
        entries: entries as u32,
        after: None,
    }
}

/// The part of `whole` that answers `what`.
#[cfg(any(test, feature = "test-support"))]
pub(crate) fn served(whole: &Answer, what: &What) -> Answer {
    use alfonso_chat::list::shared::{Entry, Kind, Stretch};

    let (view, many) = match what {
        What::Watch { view, entries, .. } | What::Read { view, entries, .. } => {
            (*view, *entries as usize)
        }
    };
    let own: Vec<&Entry> = whole
        .entries
        .iter()
        .filter(|entry| entry.kind != Kind::Chat && (view == View::Full || entry.simple))
        .collect();
    let mut never_seen = Vec::new();
    let at = |place: &str| own.partition_point(|entry| *entry.place < *place);
    let range = match what {
        What::Watch { .. } => own.len().saturating_sub(many)..own.len(),
        What::Read { of, .. } => match of {
            Of::Before(place) => at(place).saturating_sub(many)..at(place),
            Of::From(place) => at(place)..(at(place) + many).min(own.len()),
            Of::Around(target) => {
                let found = own.iter().position(|entry| match target {
                    Target::Entry(id) => entry.id == *id,
                    Target::Message(name) => entry.message.as_ref() == Some(name),
                    Target::Call(key) => entry.content.get("callKey") == Some(&key.as_str().into()),
                });
                found.map_or(0..0, |at| {
                    at.saturating_sub(many / 2)..(at + many / 2).min(own.len())
                })
            }
            Of::Entries(ids) => {
                let mut answer = Answer::default();
                for id in ids {
                    match whole.entries.iter().find(|entry| entry.id == *id) {
                        Some(entry) => answer.entries.push(entry.clone()),
                        None => never_seen.push(id.clone()),
                    }
                }
                answer.log.clone_from(&whole.log);
                answer.as_of = whole.as_of;
                answer.never_seen = never_seen;
                return answer;
            }
        },
    };
    let mut answer = Answer::default();
    answer.log.clone_from(&whole.log);
    (answer.as_of, answer.at_ms, answer.view) = (whole.as_of, whole.at_ms, view);
    let place = |at: usize| own.get(at).map(|entry| entry.place.clone());
    let from = (range.start > 0).then(|| place(range.start)).flatten();
    let before = match what {
        What::Read {
            of: Of::Before(before),
            ..
        } => Some(before.clone()),
        _ => place(range.end),
    };
    // A watch on an empty Conversation still covers the end of the chat.
    // Without that stretch its first live reply falls outside the known
    // rows, even though the watch delivered it.
    if !range.is_empty()
        || matches!(what, What::Watch { .. })
        || matches!(
            what,
            What::Read {
                of: Of::Before(_),
                ..
            }
        )
    {
        answer.stretches = vec![Stretch::new(from, before)];
    }
    let chat = whole
        .entries
        .iter()
        .filter(|entry| entry.kind == Kind::Chat);
    let entries = own[range].iter().copied().chain(chat);
    answer.entries = entries.cloned().collect();
    answer
}

#[cfg(test)]
impl Data {
    /// Has the list of `chat` say this of how the chat stands, as a watch does:
    /// the members of its entry `chat` that differ from now on. Those not named
    /// stay as they are, and `null` takes one away.
    #[track_caller]
    pub(crate) fn chat_stands_now(&mut self, chat: &Key, content: serde_json::Value) {
        let serde_json::Value::Object(content) = content else {
            panic!("the content of an entry is an object, not {content}");
        };
        let held = ShownBy::peek(&self.chat_lists).held(chat);
        let held = held.expect("the chat is held");
        let (log, as_of) = held.resume(View::Full).expect("the chat's end is held");
        let mut answer = Answer::told(log, View::Full, as_of, as_of + 1);
        let mut entry = held.chat().expect("the chat says how it stands").clone();
        entry.rev = as_of + 1;
        entry.content.extend(content);
        entry.content.retain(|_, value| !value.is_null());
        answer.entries = vec![entry];
        self.hear_chat_list(chat, &answer);
    }

    /// Puts these members on the entry of the call `call`, as Chat Views does when
    /// the call's maker recorded something. A running call with a record has ended.
    #[track_caller]
    pub(crate) fn record_call(&mut self, chat: &Key, call: &str, members: serde_json::Value) {
        use alfonso_chat::list::shared::State;

        let serde_json::Value::Object(members) = members else {
            panic!("the content of an entry is an object, not {members}");
        };
        let held = ShownBy::peek(&self.chat_lists).held(chat);
        let held = held.expect("the chat is held");
        let (log, as_of) = held.resume(View::Full).expect("the chat's end is held");
        let mut answer = Answer::told(log, View::Full, as_of, as_of + 1);
        let runs = held.runs(View::Full);
        let mut entries = runs.iter().flat_map(|run| &run.entries);
        let is_it = |entry: &&&_| {
            let entry: &alfonso_chat::list::shared::Entry = entry;
            entry.content.get("callKey").and_then(|key| key.as_str()) == Some(call)
        };
        let mut entry = (**entries.find(is_it).expect("the call has an entry")).clone();
        entry.rev = as_of + 1;
        if entry.state == State::Running && members.contains_key("record") {
            entry.state = State::Settled;
        }
        entry.content.extend(members);
        entry.content.retain(|_, value| !value.is_null());
        answer.entries = vec![entry];
        self.hear_chat_list(chat, &answer);
    }
}

fn bytes(answer: &Answer) -> Vec<u8> {
    serde_json::to_vec(answer).expect("an answer can be written")
}

#[cfg(test)]
impl Data {
    /// As when `chat` has had no watch for a while, or has one again.
    pub(crate) fn chat_stands_still_now(&mut self, chat: &Key, still: bool) {
        let lists = ShownBy::quiet(&mut self.chat_lists);
        lists.by.get_mut(chat).expect("the chat is held").still = still;
    }
}
