//! Runs a "They match" that takes this app along: it hands core's rules
//! (`panes::computers::together`) what happened since the last poll and does
//! what they say. The one press was let through the input gate with an
//! operation that names every write made here, so none asks the gate again;
//! each goes out once, and only in the rules' order.
//!
//! All of it runs from the app's poll and none of it from a page, so leaving
//! the page or closing the window it began in changes nothing.

use std::time::Instant;

use alfonso_core::panes::computers::one_step::{Standing, standing};
use alfonso_core::panes::computers::together::{
    Action, Along, End, Event, Report, Together, refused_words,
};
use alfonso_core::wire::pairing::Step;
use alfonso_core::wire::remote_pairing_batch::{
    Failure, Refusal, Reply, State, Write, WriteStatus,
};

use super::{NO_LINK, answer, answered, waits};
use crate::panes::computers::one_step::Owner;
use crate::shown::Shown;
use crate::source::one_step;
use crate::state::App;

/// The pairing that takes this app along, if one does.
#[derive(Default)]
pub(crate) struct Held {
    going: Option<Going>,
    /// What a picture says goes along with "They match".
    pub(crate) scene: Option<Along>,
    /// The pairing, by its generation, for which the person ticked that the
    /// other computer may add computers here. The next pairing begins without
    /// the tick.
    pub(crate) adds_computers: Option<u64>,
}

struct Going {
    rules: Together,
    /// The one-use id of the request to add the app, the same for each try.
    request_id: String,
    /// The connection to the daemon the person's yes is given on.
    epoch: Option<u64>,
    also_pairs: Vec<alfonso_core::wire::pairing::AlsoPair>,
    take_place_of: Option<String>,
    /// The deadline the poll was last asked to run at.
    woken: Option<Instant>,
}

impl Held {
    fn rules(&self) -> Option<&Together> {
        self.going.as_ref().map(|going| &going.rules)
    }

    /// The computer the app is being added to with no press to come, by its
    /// fingerprint.
    pub(crate) fn adds_to(&self) -> Option<&str> {
        self.rules()
            .filter(|rules| rules.under_way())
            .map(|rules| rules.computer.as_str())
    }

    /// For a picture: the app is being added to `computer`.
    pub(crate) fn scene_adding(&mut self, computer: &str) {
        let along = Along {
            device_key: String::new(),
            approval: None,
            computers: None,
        };
        let (mut rules, _) = Together::pressed(computer.into(), 0, along);
        rules.apply(Event::Paired { typed: false }, Instant::now());
        self.going = Some(Going {
            rules,
            request_id: String::new(),
            epoch: None,
            also_pairs: Vec::new(),
            take_place_of: None,
            woken: None,
        });
    }
}

/// Starts what a press on "They match" for `window` allows, which the input
/// gate has just let through with `along` named in its operation.
pub(super) fn start(
    s: &mut App,
    window: u64,
    along: Along,
    also_pairs: Vec<alfonso_core::wire::pairing::AlsoPair>,
    take_place_of: Option<String>,
) {
    let Some(session) = s.data.computer_pairing.session.as_ref() else {
        return;
    };
    let computer = session.fingerprint.clone();
    waits(s, true);
    let (rules, first) = Together::pressed(computer, window, along);
    s.panes.computers.together.going = Some(Going {
        rules,
        request_id: alfonso_fed::batch::request_id(),
        epoch: s.data.sign_ins_transport_epoch,
        also_pairs,
        take_place_of,
        woken: None,
    });
    let next = run(s, first);
    if let Some(event) = next {
        apply(s, event);
    }
    s.wake_for_poll();
}

/// Follows a pairing that takes this app along. It runs before the poll that
/// puts a finished pairing away, and sees its end first.
pub(crate) fn poll(s: &mut App) -> bool {
    look_at_key(s);
    let mut changed = take_answer(s);
    for event in seen(s) {
        changed |= apply(s, event);
    }
    changed |= put_batch_away(s);
    wake(s);
    changed
}

/// Has the key store looked at while a pairing that could take this app along
/// is open, so that it is known by the time of the press whether the approval
/// key goes too. The look asks the person nothing, and nothing waits for it.
fn look_at_key(s: &mut App) {
    let open = s
        .data
        .computer_pairing
        .session
        .as_ref()
        .is_some_and(|session| matches!(session.step, Step::Connecting { .. } | Step::Code { .. }));
    if open && s.panes.computers.account.device_key().is_some() {
        s.data.approval_keys.need_keys();
    }
}

/// Takes the answer to a "They match" that named this app. The strip says how
/// it went, as it does for any other answer, unless the rules answer once more
/// without the app: then it goes on waiting, with no frame drawn in between.
fn take_answer(s: &mut App) -> bool {
    let pairing = Shown::peek(&s.data.computer_pairing);
    let waits = pairing
        .session
        .as_ref()
        .is_some_and(|session| session.answer.is_some());
    if !waits {
        return false;
    }
    let generation = pairing.generation();
    let mut taken = None;
    s.data
        .computer_pairing
        .change(generation, |session| taken = session.answer.take());
    let Some(result) = taken else {
        return false;
    };
    let words = result.clone().map_err(|refused| refused.words);
    answered(&mut s.data, generation, words, false);
    apply(s, Event::Answered(result));
    true
}

/// What happened since the last poll, in the order it is to be taken.
fn seen(s: &mut App) -> Vec<Event> {
    let mut events = Vec::new();
    let made = s.data.approval_keys.take_made();
    let held = &Shown::peek(&s.panes.computers).together;
    let Some(going) = &held.going else {
        return events;
    };
    let rules = &going.rules;
    if s.data.sign_ins_transport_epoch != going.epoch {
        events.push(Event::EpochChanged);
    }
    events.extend(made.map(Event::KeyMade));
    if !rules.under_way() {
        let session = Shown::peek(&s.data.computer_pairing).session.as_ref();
        let session = session.filter(|session| session.window == Some(rules.window));
        match session.map(|session| &session.step) {
            Some(Step::Paired { typed, .. }) => events.push(Event::Paired { typed: *typed }),
            Some(step) if !step.ended() => {}
            _ => events.push(Event::NotPaired),
        }
        return events;
    }
    if !on_way(s, &rules.computer) {
        events.push(Event::Stopped);
    }
    if rules.reads_list() && s.panes.computers.account.paired(&rules.computer) {
        events.push(Event::ListRead);
    }
    if rules.follows_batch() {
        events.extend(report(s, rules).map(Event::BatchReported));
    }
    if rules.follows_key() {
        let answer = s.data.approval_keys.after_pairing(&rules.computer);
        events.extend(answer.map(Event::KeyAnswered));
    }
    let now = crate::gate::now(s);
    if rules.due().is_some_and(|due| now >= due) {
        events.push(Event::Tick);
    }
    events
}

/// Whether the row of `computer` still goes on from the pairing: the person
/// hasn't pressed "Not now", and the computers weren't unpaired.
fn on_way(s: &App, computer: &str) -> bool {
    let ways = &Shown::peek(&s.panes.computers).onward;
    ways.of(Shown::peek(&s.data.computer_pairing), computer)
        .is_some()
}

/// How adding the app stands, from Connected Devices' answer and then from
/// the app's own side, which alone knows that the app was let in.
fn report(s: &App, rules: &Together) -> Option<Report> {
    let computers = Shown::peek(&s.panes.computers);
    if computers.one_step.owner != Some(Owner::Together) {
        return None;
    }
    let batch = Shown::peek(&s.data.one_step);
    let (_, status) = batch.open()?;
    match status {
        WriteStatus::Sending => return None,
        WriteStatus::Answered(Err(failure)) => return Some(Report::Refused(failure.clone())),
        WriteStatus::Answered(Ok(Reply::Cancelled)) => return Some(Report::Unknown),
        WriteStatus::Answered(Ok(Reply::Opened(_))) => {}
    }
    let account = &computers.account;
    let id = rules.computer.as_str();
    let (name, here) = names(s, id);
    if let Some(words) = &account.batch.failed {
        return Some(Report::not_started(&name, words.clone()));
    }
    let of = |standing: &Standing| Report::of(&here, &name, &id[..8.min(id.len())], standing);
    let ended = if account.batch.progress.is_some() {
        match account.batch_standing(id) {
            Some(standing) => of(&standing),
            // The run is over and says nothing of this computer.
            None => account.batch_ended().then_some(Report::Unknown),
        }
    } else if let Some(snapshot) = &batch.snapshot
        && matches!(snapshot.state, State::Ended(_))
    {
        // The batch ended before this app's side said anything. Being let in
        // by the other computer alone doesn't make the app paired with it.
        let target = snapshot.targets.iter().find(|t| t.fingerprint == id);
        match target.and_then(|target| of(&standing(target.state, true))) {
            Some(Report::Added) | None => Some(Report::Unknown),
            ended => ended,
        }
    } else {
        None
    };
    ended.or(Some(Report::Opened))
}

/// The other computer's name and this one's, as the page shows them.
fn names(s: &App, computer: &str) -> (String, String) {
    let name = s
        .data
        .computer_label(computer)
        .unwrap_or("the other computer");
    let here = s.data.this_label().unwrap_or("this computer");
    (name.to_owned(), here.to_owned())
}

/// Hands the rules `event`, does what they say and whatever follows from it
/// at once, and leads the row on when it is over. True when the row changed.
fn apply(s: &mut App, event: Event) -> bool {
    let mut next = Some(event);
    let mut changed = false;
    while let Some(event) = next.take() {
        let now = crate::gate::now(s);
        // Most polls change nothing the row shows, and a loud write would
        // draw every Computers page again.
        let held = &mut Shown::quiet(&mut s.panes.computers).together;
        let Some(going) = held.going.as_mut() else {
            return changed;
        };
        let before = going.rules.under_way();
        let action = going.rules.apply(event, now);
        let after = going.rules.under_way();
        let over = going.rules.end().cloned();
        let computer = going.rules.computer.clone();
        if before != after {
            touch(s);
            changed = true;
        }
        if let Some(action) = action {
            next = run(s, action);
            // What was planned goes out in a poll of its own.
            s.wake_for_poll();
        }
        if let Some(end) = over {
            finish(s, &computer, end);
            return true;
        }
    }
    changed
}

/// Has the Computers pages drawn again: what the row of the pairing shows
/// changed.
fn touch(s: &mut App) {
    Shown::apply(&mut s.panes.computers, |_| true);
}

/// Does what the rules say. Gives what is already known to have come of it.
fn run(s: &mut App, action: Action) -> Option<Event> {
    let held = &Shown::peek(&s.panes.computers).together;
    let going = held.going.as_ref()?;
    let window = going.rules.window;
    let computer = going.rules.computer.clone();
    match action {
        Action::MakeKey => {
            if s.live.is_none() && !cfg!(test) {
                return Some(Event::KeyMade(None));
            }
            s.data.approval_keys.make_for_pairing();
        }
        Action::Confirm(mut allows) => {
            // Preparing this app's keys or falling back without the app can
            // take time. Neither can replace a pairing the person didn't see.
            if !super::still_matches(s, window, &going.also_pairs, going.take_place_of.as_deref()) {
                let generation = s.data.computer_pairing.generation();
                s.data.computer_pairing.change(generation, |session| {
                    if session.window == Some(window) {
                        session.sending = false;
                        session.confirming = false;
                    }
                });
                return Some(Event::Stopped);
            }
            allows.take_place_of = going.take_place_of.clone();
            answer(s, window, true, allows);
        }
        Action::NotSent => {
            let generation = s.data.computer_pairing.generation();
            answered(&mut s.data, generation, Err(NO_LINK.into()), false);
        }
        Action::OpenBatch => {
            if !s.data.one_step.ended() {
                // A phone's or app's own batch started meanwhile.
                let busy = Failure::Refused(Refusal::Busy);
                return Some(Event::BatchReported(Report::Refused(busy)));
            }
            let write = Write::OpenLocal {
                device_key: going.rules.along().device_key.clone(),
                request_id: going.request_id.clone(),
                window_id: Some(window),
            };
            let computers = &mut s.panes.computers;
            computers.account.put_away_batch();
            computers.one_step.owner = Some(Owner::Together);
            one_step::send(s, write);
        }
        Action::ReadList => {
            Shown::quiet(&mut s.data.computers).ask_now();
            s.panes.computers.account.read_pairing(&computer);
        }
        Action::ConfirmKey => {
            let approval = going.rules.approval()?.clone();
            let device_key = going.rules.along().device_key.clone();
            let keys = &mut s.data.approval_keys;
            return keys
                .start_after_pairing(&computer, window, &device_key, &approval)
                .map(Event::KeyAnswered);
        }
        Action::StopBatch => stop_batch(s),
        Action::StopKey => s.data.approval_keys.stop_after_pairing(&computer),
    }
    None
}

/// Lets go of the batch that adds this app: its own side stops where it is.
fn stop_batch(s: &mut App) {
    if s.panes.computers.one_step.owner != Some(Owner::Together) {
        return;
    }
    one_step::put_away(&mut s.data);
    s.panes.computers.account.put_away_batch();
    s.panes.computers.one_step.owner = None;
}

/// Leads the row on to what is left to do, with its buttons.
fn finish(s: &mut App, computer: &str, end: End) {
    alfonso_core::log_line!(
        "computers: taking this app along ended: {}",
        match &end {
            End::Early => "only the computers pair",
            End::NotAdded(None) => "it isn't known to be added",
            End::NotAdded(Some(_)) | End::Failed(_) => "it wasn't added",
            End::Added => "it is added",
        }
    );
    s.panes.computers.together.going = None;
    // A row whose way the person ended stays as it is.
    let on_way = on_way(s, computer);
    match end {
        End::Early => return,
        End::Added if on_way => {
            s.panes.computers.onward.added(computer);
            // The link to it is worth trying at once.
            s.panes.computers.account.check_connections();
        }
        End::NotAdded(Some(failure)) if on_way => {
            let (name, here) = names(s, computer);
            let words = refused_words(&name, &here, &failure);
            s.panes.computers.onward.refuse(computer, words);
        }
        End::Failed(failed) if on_way => s.panes.computers.onward.fail(computer, failed),
        _ => {}
    }
    if !s.panes.computers.onward.is_added(computer) {
        stop_batch(s);
    }
}

/// Puts the batch away once this app's side of it has ended. Until then it is
/// followed even after the app was added, since the side still reports its end
/// to Connected Devices.
fn put_batch_away(s: &mut App) -> bool {
    let computers = Shown::peek(&s.panes.computers);
    let follows = computers
        .together
        .rules()
        .is_some_and(Together::follows_batch);
    if computers.one_step.owner != Some(Owner::Together) || follows {
        return false;
    }
    let account = &computers.account;
    let over = account.batch_ended()
        || (account.batch.progress.is_none() && Shown::peek(&s.data.one_step).ended());
    if over {
        stop_batch(s);
    }
    over
}

/// Has the poll run again when the rules next have something to do. A window
/// at rest draws no frame by itself, and the one this began in may be closed.
fn wake(s: &mut App) {
    let held = &mut Shown::quiet(&mut s.panes.computers).together;
    let Some(going) = held.going.as_mut() else {
        return;
    };
    let due = going.rules.due();
    if due == going.woken {
        return;
    }
    going.woken = due;
    if let (Some(due), Some(live)) = (due, &*s.live) {
        live.wake_in(due.saturating_duration_since(Instant::now()));
    }
}

#[cfg(test)]
impl Held {
    /// Whether nothing of it goes on.
    pub(crate) fn is_over(&self) -> bool {
        self.going.is_none()
    }
}
