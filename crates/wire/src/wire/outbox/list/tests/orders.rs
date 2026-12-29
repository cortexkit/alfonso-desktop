//! Messages on their way in every order that a slow network, a restart, another
//! device and the person can bring about.
//!
//! [`Views`] stands for Chat Views and the runner behind it, [`World`] for this
//! app with its outbox, its list and a network that loses and delays what it
//! likes. After each step the outbox takes in the list, as the app does.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use super::*;

/// How a message stands with Chat Views.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    /// Chat Views holds it for a runner that is away.
    Held,
    /// It waits for its turn with the runner.
    Queued,
    /// The Fonso has read it: the number of its place.
    Read(u64),
    Refused(&'static str),
    Unconfirmed,
    Withdrawn,
}

/// The computer that serves the chat.
#[derive(Default)]
struct Views {
    now: u64,
    read: u64,
    /// By name: the version, and how it stands.
    messages: BTreeMap<String, (u64, At)>,
}

impl Views {
    /// Takes a request. The same id twice is one message.
    fn take(&mut self, id: &str, at: At) {
        if !self.messages.contains_key(id) {
            self.set(id, at);
        }
    }

    fn set(&mut self, id: &str, at: At) {
        self.now += 1;
        self.messages.insert(id.into(), (self.now, at));
    }

    fn entry(&self, id: &str) -> Option<Value> {
        let (rev, at) = *self.messages.get(id)?;
        Some(match at {
            At::Held => person(id, rev, "waiting", held_until(T0 + 600_000)),
            At::Queued => person(id, rev, "waiting", json!({})),
            At::Refused(why) => person(id, rev, "refused", json!({"reason": why})),
            At::Unconfirmed => person(id, rev, "unknown", json!({})),
            At::Withdrawn => withdrawn(id, rev),
            At::Read(place) => json!({
                "id": id, "rev": rev, "kind": "person", "simple": true,
                "message": format!("m-{id}"), "place": format!("{place:010}.00000"),
            }),
        })
    }

    /// What a watch says first: everything since `after`, or the newest of the
    /// chat, from the last message that was read on.
    fn opening(&self, after: Option<u64>) -> Answer {
        if let Some(after) = after {
            return self.since(after);
        }
        let from = format!("{:010}.00000", self.read);
        let entries = self.messages.keys().filter_map(|id| self.entry(id));
        let entries =
            entries.filter(|entry| entry["place"].as_str().is_some_and(|place| *place >= *from));
        answer(json!({
            "log": "a", "asOf": self.now, "stretches": [{"from": from}],
            "entries": entries.collect::<Vec<_>>(),
        }))
    }

    fn since(&self, after: u64) -> Answer {
        let new = self.messages.iter().filter(|(_, (rev, _))| *rev > after);
        let entries: Vec<_> = new.filter_map(|(id, _)| self.entry(id)).collect();
        answer(json!({
            "log": "a", "asOf": self.now, "after": after, "entries": entries,
        }))
    }

    fn by_name(&self, ids: &[String]) -> Answer {
        let entries: Vec<_> = ids.iter().filter_map(|id| self.entry(id)).collect();
        let never = ids.iter().filter(|id| !self.messages.contains_key(*id));
        answer(json!({
            "log": "a", "asOf": self.now, "entries": entries,
            "neverSeen": never.collect::<Vec<_>>(),
        }))
    }
}

/// A read by name on its way.
struct Read {
    ids: Vec<String>,
    openings: u32,
    /// Chat Views has said this, and the app hasn't heard it yet.
    says: Option<Answer>,
}

/// What the world knows of one message the person wrote, by its words.
#[derive(Default)]
struct Wrote {
    /// Every id its words were sent under.
    sent_as: BTreeSet<String>,
    /// How often the person asked for a new id, by Send again.
    renewed: usize,
    /// The person deleted it or took it back to edit.
    put_away: bool,
    /// Somebody took it back on another device.
    withdrawn: bool,
}

struct World {
    dice: u64,
    now: i64,
    views: Views,
    outbox: Outbox,
    held: Held,
    /// The number the watch has told up to. None while the chat is left.
    watch: Option<u64>,
    notices: VecDeque<Answer>,
    reads: Vec<Read>,
    /// Requests that left and haven't reached Chat Views, by id.
    slow: Vec<String>,
    /// The ids whose answer the outbox waits for.
    calls: Vec<String>,
    wrote: BTreeMap<String, Wrote>,
    log: Vec<String>,
}

impl World {
    fn new(seed: u64) -> Self {
        Self {
            dice: seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
            now: T0,
            views: Views::default(),
            outbox: Outbox::default(),
            held: Held::new(),
            watch: None,
            notices: VecDeque::new(),
            reads: Vec::new(),
            slow: Vec::new(),
            calls: Vec::new(),
            wrote: BTreeMap::new(),
            log: Vec::new(),
        }
    }

    fn roll(&mut self, sides: usize) -> usize {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        (self.dice >> 11) as usize % sides.max(1)
    }

    fn pick<T: Clone>(&mut self, of: &[T]) -> Option<T> {
        let at = self.roll(of.len());
        of.get(at).cloned()
    }

    fn step(&mut self) {
        match self.roll(20) {
            0 | 1 if self.wrote.len() < 4 => self.write(),
            0..=4 => self.a_request_arrives(),
            5 => self.an_answer_is_lost(),
            6 => self.a_send_never_leaves(),
            7..=9 => self.a_runner_moves(),
            10 => self.somebody_withdraws(),
            11 | 12 => self.a_notice_comes(),
            13 => self.leave(),
            14 => self.come_back(),
            15 => self.ask(),
            16 => self.a_read_goes_on(),
            17 => self.restart(),
            18 => self.time_passes(),
            _ => self.press(),
        }
        self.settle();
        self.send();
        self.check();
    }

    fn write(&mut self) {
        let words = format!("words {}", self.wrote.len());
        let mut sent = message(&super::super::super::new_id(), SendState::Sending);
        sent.text = words.clone();
        let id = sent.id.clone();
        self.log.push(format!("{words}: written as {id}"));
        self.wrote.insert(words, Wrote::default());
        self.outbox.enqueue(sent);
        self.outbox.ready(&id);
    }

    /// Hands on what the outbox lets go now.
    fn send(&mut self) {
        for id in go(&mut self.outbox) {
            let words = self.outbox.get(&id).unwrap().text;
            self.log.push(format!("{words}: goes as {id}"));
            self.wrote
                .get_mut(&words)
                .unwrap()
                .sent_as
                .insert(id.clone());
            self.slow.push(id.clone());
            self.calls.push(id);
        }
    }

    fn a_request_arrives(&mut self) {
        if self.slow.is_empty() {
            return;
        }
        let at = self.roll(self.slow.len());
        let id = self.slow.remove(at);
        let at = [At::Held, At::Queued][self.roll(2)];
        self.views.take(&id, at);
        self.log.push(format!("{id} reaches Chat Views"));
        self.tell();
        if self.roll(3) > 0 {
            let held = self.views.messages[&id].1 == At::Held;
            let receipt = json!({"result": {"ok": true, "held": held}});
            self.answer(&id, Ok(receipt.to_string().into_bytes()));
        }
    }

    fn answer(&mut self, id: &str, result: Result<Vec<u8>, CallError>) {
        let Some(at) = self.calls.iter().position(|call| call == id) else {
            return;
        };
        self.calls.remove(at);
        self.log
            .push(format!("{id} is answered: {}", result.is_ok()));
        if let Some(sent) = self.outbox.get(id) {
            let delivery = sent.recorded_delivery(result);
            self.outbox.apply_delivery_at(id, delivery, self.now);
        }
    }

    /// The request may be lost with it, or still be on its way.
    fn an_answer_is_lost(&mut self) {
        if let Some(id) = self.pick(&self.calls.clone()) {
            if self.roll(2) == 0 {
                self.slow.retain(|slow| *slow != id);
                self.log.push(format!("{id} is lost"));
            }
            self.answer(&id, Err(CallError::OutcomeUnknown("lost".into())));
        }
    }

    fn a_send_never_leaves(&mut self) {
        // Only a request that is still here can turn out not to have left.
        let here: Vec<_> = self.calls.clone();
        let here: Vec<_> = here
            .into_iter()
            .filter(|id| self.slow.contains(id) && !self.views.messages.contains_key(id))
            .collect();
        if let Some(id) = self.pick(&here) {
            let at = self.slow.iter().rposition(|slow| *slow == id).unwrap();
            self.slow.remove(at);
            let error = match self.roll(2) {
                0 => subc_protocol::FrameBuildError::BodyExceedsMax {
                    body_len: 2,
                    max: 1,
                }
                .into(),
                _ => CallError::Module(serde_json::from_value(refused_for_now()).unwrap()),
            };
            self.answer(&id, Err(error));
        }
    }

    fn a_runner_moves(&mut self) {
        let ids: Vec<_> = self.views.messages.keys().cloned().collect();
        let Some(id) = self.pick(&ids) else {
            return;
        };
        let read = At::Read(self.views.read + 1);
        let refused = At::Refused(["runner_unavailable", "expired"][self.roll(2)]);
        let next = match self.views.messages[&id].1 {
            At::Held => [At::Queued, At::Queued, refused][self.roll(3)],
            At::Queued => [read, read, refused, At::Unconfirmed][self.roll(4)],
            At::Unconfirmed => read,
            _ => return,
        };
        if next == read {
            self.views.read += 1;
        }
        self.log.push(format!("{id} is {next:?}"));
        self.views.set(&id, next);
        self.tell();
    }

    fn somebody_withdraws(&mut self) {
        let ids: Vec<_> = self.views.messages.keys().cloned().collect();
        let Some(id) = self.pick(&ids) else {
            return;
        };
        if matches!(self.views.messages[&id].1, At::Read(_) | At::Withdrawn) {
            return;
        }
        self.log.push(format!("{id} is withdrawn elsewhere"));
        self.views.set(&id, At::Withdrawn);
        for wrote in self.wrote.values_mut() {
            wrote.withdrawn |= wrote.sent_as.contains(&id);
        }
        self.tell();
    }

    /// A watch that is open gets a notice.
    fn tell(&mut self) {
        if let Some(after) = self.watch {
            self.notices.push_back(self.views.since(after));
            self.watch = Some(self.views.now);
        }
    }

    fn a_notice_comes(&mut self) {
        if let Some(notice) = self.notices.pop_front() {
            self.log.push(format!("a notice, as of {}", notice.as_of));
            assert_eq!(self.held.noticed(&notice), Taken::Done);
        }
    }

    fn leave(&mut self) {
        self.log.push("the chat is left".into());
        self.watch = None;
        self.notices.clear();
    }

    fn come_back(&mut self) {
        if self.watch.is_some() {
            return;
        }
        let after = self.held.resume(View::Full).map(|(_, after)| after);
        // Chat Views may not remember that far back.
        let after = after.filter(|_| self.roll(3) > 0);
        self.log.push(format!("the chat opens after {after:?}"));
        assert_eq!(self.held.opened(&self.views.opening(after)), Taken::Done);
        self.watch = Some(self.views.now);
    }

    fn ask(&mut self) {
        let ids = asks(&self.outbox, &self.held);
        if self.watch.is_none() || ids.is_empty() {
            return;
        }
        for read in &self.reads {
            let twice = ids.iter().any(|id| read.ids.contains(id));
            assert!(!twice, "asked twice: {ids:?}\n{}", self.log.join("\n"));
        }
        self.log.push(format!("asks for {ids:?}"));
        self.outbox.asked(&ids);
        self.reads.push(Read {
            ids,
            openings: self.held.openings(),
            says: None,
        });
    }

    fn a_read_goes_on(&mut self) {
        if self.reads.is_empty() {
            return;
        }
        let at = self.roll(self.reads.len());
        if self.reads[at].says.is_none() {
            self.reads[at].says = Some(self.views.by_name(&self.reads[at].ids));
            return;
        }
        // Everything the watch had to tell before it comes first.
        while !self.notices.is_empty() {
            self.a_notice_comes();
            self.settle();
        }
        let read = self.reads.remove(at);
        let says = read.says.unwrap();
        let taken = self.held.read(&says, read.openings);
        self.log.push(format!(
            "{:?} answered: {taken:?}, never seen {:?}",
            read.ids, says.never_seen
        ));
        if taken == Taken::Done {
            self.settle();
            self.outbox.never_seen(&says.never_seen);
        }
        self.outbox.answered(&read.ids);
    }

    fn restart(&mut self) {
        self.log.push("the app closes and opens".into());
        self.outbox = reopened(&self.outbox);
        self.calls.clear();
        self.reads.clear();
        self.leave();
        let kept = self.held.keep(30, usize::MAX);
        self.held = Held::from_kept(&kept).unwrap_or_default();
    }

    fn time_passes(&mut self) {
        self.now += [2_000, 40_000, 700_000][self.roll(3)];
        let clock = (self.now - T0) as f64 / 1000.;
        let due = self.outbox.due_retries_at(clock, self.now).due;
        if !due.is_empty() {
            self.log.push(format!("due again: {due:?}"));
        }
    }

    fn press(&mut self) {
        let ids: Vec<_> = self
            .outbox
            .sent
            .iter()
            .map(|sent| sent.id.clone())
            .collect();
        let Some(id) = self.pick(&ids) else {
            return;
        };
        let offers = self.outbox.offers_at(&id, self.now);
        let Some(choice) = self.pick(&offers) else {
            return;
        };
        self.log
            .push(format!("the person presses {choice:?} on {id}"));
        let words = self.outbox.get(&id).unwrap().text;
        let wrote = self.wrote.get_mut(&words).unwrap();
        match choice {
            Choice::TryNow | Choice::TryAgain => {
                let was = state_of(&self.outbox, &id);
                let Some(goes) = self.outbox.retry(&id) else {
                    // Try now stays while a try is under way, and does nothing.
                    assert_eq!(was, SendState::Sending, "offered for nothing");
                    return;
                };
                wrote.renewed += usize::from(goes != id);
                assert!(choice == Choice::TryAgain || goes == id);
                self.outbox.ready(&goes);
            }
            Choice::Edit => {
                self.outbox.edit(&id);
                assert_eq!(self.outbox.take_editing("a")[0].text, words);
                wrote.put_away = true;
            }
            Choice::Delete | Choice::Discard => {
                self.outbox.discard(&id);
                wrote.put_away = true;
            }
            Choice::SendNow | Choice::ChooseModel | Choice::CallDoctor => {}
        }
    }

    fn settle(&mut self) {
        let settled = settle(&mut self.outbox, &self.held);
        let arrived: Vec<_> = settled.arrived.into_iter().map(|one| one.id).collect();
        for id in &arrived {
            let at = self.views.messages.get(id).map(|(_, at)| *at);
            assert!(matches!(at, Some(At::Read(_))), "{id} arrived: {at:?}");
        }
        self.outbox.drop_ids(&arrived);
    }

    fn check(&self) {
        let story = || self.log.join("\n");
        for (words, wrote) in &self.wrote {
            assert!(
                wrote.sent_as.len() <= 1 + wrote.renewed,
                "{words} went under a new id by itself: {:?}\n{}",
                wrote.sent_as,
                story()
            );
            let here = self.outbox.sent.iter().filter(|sent| sent.text == *words);
            let here: Vec<_> = here.collect();
            assert!(here.len() <= 1, "{words} is here twice\n{}", story());
            let there: Vec<_> = wrote
                .sent_as
                .iter()
                .filter_map(|id| Some((id, self.views.messages.get(id)?.1)))
                .filter(|(_, at)| *at != At::Withdrawn)
                .collect();
            let gone = wrote.put_away || wrote.withdrawn;
            // The words: in the outbox, or safe with Chat Views.
            assert!(
                gone || !here.is_empty() || !there.is_empty(),
                "{words} is lost\n{}",
                story()
            );
            let Some(sent) = here.first() else {
                continue;
            };
            // The row: the list draws it once it has the entry, and that entry
            // is then one that the person can still do something about.
            assert!(!self.held.is_withdrawn(&sent.id), "{words}\n{}", story());
            if let Some(entry) = self.held.entry(&sent.id) {
                assert!(
                    QueuedSend::of_entry(entry).is_some(),
                    "{words} is drawn by the list and the outbox\n{}",
                    story()
                );
            }
        }
    }

    /// The network heals, the runner goes on, and nobody presses anything.
    fn calm_down(&mut self) {
        for _ in 0..12 {
            self.come_back();
            while !self.slow.is_empty() {
                self.a_request_arrives();
            }
            for id in self.calls.clone() {
                let known = self.views.messages.contains_key(&id);
                assert!(known, "{id} neither lost nor arrived");
                self.answer(&id, Err(CallError::OutcomeUnknown("lost".into())));
            }
            while !self.notices.is_empty() {
                self.a_notice_comes();
            }
            self.settle();
            self.ask();
            while !self.reads.is_empty() {
                self.a_read_goes_on();
            }
            self.now += 40_000;
            let clock = (self.now - T0) as f64 / 1000.;
            self.outbox.due_retries_at(clock, self.now);
            self.settle();
            self.send();
            self.check();
        }
        let story = || self.log.join("\n");
        assert!(asks(&self.outbox, &self.held).is_empty(), "{}", story());
        for (words, wrote) in &self.wrote {
            let here = self.outbox.sent.iter().any(|sent| sent.text == *words);
            // One that was read long ago can stand above what is held.
            let in_the_list = wrote.sent_as.iter().any(|id| {
                let read = matches!(self.views.messages.get(id), Some((_, At::Read(_))));
                read || self.held.entry(id).is_some()
            });
            assert!(
                here || in_the_list || wrote.put_away || wrote.withdrawn,
                "{words} is drawn by nobody\n{}",
                story()
            );
        }
        for sent in &self.outbox.sent {
            let entry = self.held.entry(&sent.id);
            let at = self.views.messages.get(&sent.id).map(|(_, at)| *at);
            let agrees = match at {
                Some(At::Held) => sent.state == SendState::Held,
                Some(At::Queued) => sent.state == SendState::Taken,
                Some(At::Refused("runner_unavailable")) => {
                    sent.state == SendState::RunnerUnavailable
                }
                Some(At::Refused(_)) => matches!(sent.state, SendState::NotSent(_)),
                Some(At::Unconfirmed) => sent.state == SendState::Unconfirmed,
                Some(At::Read(_) | At::Withdrawn) => false,
                // Refused for ten minutes, before it ever arrived.
                None => matches!(sent.state, SendState::TryLater(_)) && !sent.resends(),
            };
            assert!(
                agrees && entry.is_some() == at.is_some(),
                "{} is {:?} here and {at:?} there\n{}",
                sent.id,
                sent.state,
                story()
            );
        }
    }
}

#[test]
fn five_thousand_orders_draw_each_message_once_and_lose_none() {
    let (mut again, mut never, mut withdrawn) = (0, 0, 0);
    for seed in 1..=5_000 {
        let mut world = World::new(seed);
        for _ in 0..60 {
            world.step();
        }
        world.calm_down();
        let told = |what: &str| world.log.iter().any(|line| line.contains(what));
        again += usize::from(told("due again"));
        never += usize::from(told("never seen [\""));
        withdrawn += usize::from(told("withdrawn elsewhere"));
    }
    // The dice did bring about what these rules are for.
    assert!(
        again > 500 && never > 500 && withdrawn > 500,
        "{again} went again, {never} were never seen, {withdrawn} were withdrawn"
    );
}
