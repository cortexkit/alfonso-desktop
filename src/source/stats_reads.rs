//! Asks this computer and every paired one how fast its models write, for
//! the Stats for nerds pane, while a window on screen shows that pane; and,
//! once a minute, the computer each chat in sight runs on, for the speed
//! beside the chat's model. Every window, pane and chat shares the one read.
//! Core decides which computer is asked when ([`Reads`]).
//!
//! What came back is turned into the words shown right here, and a cell is
//! written only where its words differ from those it holds: most answers
//! change little, and a pane is built again for each write.
//!
//! The answers wait in a queue of their own rather than arrive as changes
//! to the fleet's data, which would have the app work out its whole model
//! again every few seconds.

use std::collections::HashMap;
use std::time::{Duration, Instant};

pub(crate) use alfonso_core::panes::chat_speed::Speeds as ChatSpeeds;
use alfonso_core::panes::chat_speed::{self, Model, Speed};
use alfonso_core::panes::stats::reads::{Ask, Computer, EVERY, Link, Place, Reads};
use alfonso_core::panes::stats::{self as rules, Details, View};
use alfonso_core::wire::Link as Daemon;
pub(crate) use alfonso_core::wire::usage_speed::Span;
use alfonso_core::wire::usage_speed::{self as wire, Failure, Reply};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::Data;
use super::links::account::Joined;
use crate::shown::{Change, Shown, ShownBy};
use crate::state::App;
use crate::views::{Component, NodeView as _};

/// What each of the three windows is made of.
pub(crate) type BySpan = HashMap<Span, Details>;

/// A chat's model on the computer the chat runs on.
pub(crate) type ChatModel = (Place, Model);

type Answer = (Ask, Result<Reply, Failure>);

pub(crate) struct Held {
    reads: Reads,
    send: mpsc::UnboundedSender<Answer>,
    answers: mpsc::UnboundedReceiver<Answer>,
    /// The call out to each computer, stopped once nothing waits for it.
    calls: HashMap<Place, (u64, AbortHandle)>,
    /// The version of the model names the words were made with.
    names: Option<u64>,
    /// When the first of the chats' speeds is too old to stand.
    speeds_end: Option<Instant>,
}

impl Default for Held {
    fn default() -> Self {
        let (send, answers) = mpsc::unbounded_channel();
        Self {
            reads: Reads::default(),
            send,
            answers,
            calls: HashMap::new(),
            names: None,
            speeds_end: None,
        }
    }
}

impl Held {
    /// The catalog ids of the models that wrote within `span`.
    pub(crate) fn catalog_ids(&self, span: Span) -> Vec<String> {
        rules::catalog_ids(&self.reads, span)
    }
}

/// The window of time picked in each window on screen that shows the pane.
fn spans_in_sight(s: &App) -> Vec<Span> {
    s.windows
        .ids()
        .into_iter()
        .filter(|&window| {
            s.windows.get(window).on_screen
                && s.panes_in_sight(window)
                    .iter()
                    .any(|(_, component)| *component == Component::Stats)
        })
        .map(|window| Shown::peek(&s.windows.get(window).panes.stats).span)
        .collect()
}

/// The computers the chats run on whose message boxes the windows on screen
/// show, each once.
fn chats_in_sight(s: &App) -> Vec<Place> {
    let mut places = Vec::new();
    let mut add = |place| {
        if !places.contains(&place) {
            places.push(place);
        }
    };
    for window in s.windows.ids() {
        if !s.windows.get(window).on_screen {
            continue;
        }
        if let Some(visit) = super::quick_sessions::area::visit(s, window) {
            if let Some(place) = quick_place(&s.data, &visit.shown.chat) {
                add(place);
            }
            continue;
        }
        let root = &s.view_of(window).root;
        for (pane, component) in s.panes_in_sight(window) {
            if component.is_chat()
                && let Some((_, agent)) = root.pane_subject(pane)
            {
                add(chat_place(&s.data, agent));
            }
        }
    }
    places
}

/// The computer the chat of `agent` runs on.
pub(crate) fn chat_place(data: &Data, agent: &str) -> Place {
    data.read_from(agent)
        .map_or(Place::Here, |computer| Place::Paired(computer.to_owned()))
}

/// The computer a quick session's chat runs on. The chat names it by its
/// machine id, and a paired one is known by the pairing that has that id.
pub(crate) fn quick_place(
    data: &Data,
    chat: &alfonso_core::wire::quick_chat::QuickChatKey,
) -> Option<Place> {
    let machine = chat.computer();
    if data.project_computers.this_computer() == Some(machine) {
        return Some(Place::Here);
    }
    data.links
        .paired_entries()
        .into_iter()
        .find(|paired| paired.box_id == Some(machine))
        .map(|paired| Place::Paired(paired.fingerprint.to_owned()))
}

/// The speed of `model` in the chats of the computer at `place`, while one
/// is known. Read as a tracked entry of its own, so another model's new
/// speed builds no chat that doesn't use it.
pub(crate) fn chat_speed<'a>(data: &'a Data, model: &ChatModel) -> Option<&'a Speed> {
    ShownBy::of(&data.chat_speeds, model).get(model)
}

/// This computer and the paired ones, each with its connection now.
fn computers(data: &Data, here: bool) -> Vec<Computer> {
    let link = Shown::peek(&data.persona_list);
    let here = Computer {
        place: Place::Here,
        name: Shown::peek(&data.this_computer).clone(),
        link: match Shown::peek(&data.link) {
            Daemon::Connecting => Link::Opening,
            // The number of this connection, which it gives up once lost.
            Daemon::Connected { .. } if here && !link.is_down() => Link::Up(link.generation),
            Daemon::Connected { .. } if !here => Link::Opening,
            _ => Link::Down,
        },
    };
    let bindings = Shown::peek(&data.computer_bindings);
    let paired = data.links.paired_computers().into_iter().map(|computer| {
        let link = match bindings.get(&computer) {
            Some(binding) => Link::Up(binding.number),
            None if data.links.account.joined == Joined::NotYet => Link::Opening,
            None => Link::Down,
        };
        Computer {
            name: data.known_computer_name(&computer),
            place: Place::Paired(computer),
            link,
        }
    });
    std::iter::once(here).chain(paired).collect()
}

/// Takes what came back and asks what is due. Says whether a window shows
/// something else now, and when the next question is due.
pub(crate) fn poll(s: &mut App) -> (bool, Option<Duration>) {
    let Some(here) = Shown::peek(&s.live)
        .as_ref()
        .map(|live| live.here_conn().is_some())
    else {
        return (false, None);
    };
    advance(s, Instant::now(), here, ask)
}

fn advance(
    s: &mut App,
    now: Instant,
    here: bool,
    mut ask: impl FnMut(&mut App, Ask),
) -> (bool, Option<Duration>) {
    let spans = spans_in_sight(s);
    let chats = chats_in_sight(s);
    // The pane's answers serve the chats too.
    let every = |place: &Place| {
        if !spans.is_empty() {
            Some(EVERY)
        } else {
            chats.contains(place).then_some(chat_speed::EVERY)
        }
    };
    let wanted = !(spans.is_empty() && chats.is_empty());
    let mut news = false;
    while let Ok((asked, answer)) = s.data.stats_reads.answers.try_recv() {
        news |= s.data.stats_reads.reads.finish(&asked, answer, now);
    }
    if wanted {
        let computers = computers(&s.data, here);
        let held = &mut s.data.stats_reads;
        news |= held.reads.follow(computers);
        let reads = &held.reads;
        held.calls.retain(|place, (ticket, call)| {
            let out = reads.is_out(place, *ticket);
            if !out {
                call.abort();
            }
            out
        });
    }
    let names = Shown::version(&s.data.model_names);
    news |= s.data.stats_reads.names.replace(names) != Some(names);
    let mut changed = news && publish(&mut s.data, &spans);
    let ended = s.data.stats_reads.speeds_end.is_some_and(|at| at <= now);
    if news || ended {
        changed |= publish_speeds(&mut s.data, now) && !chats.is_empty();
    }
    for asked in s.data.stats_reads.reads.begin(now, every) {
        ask(s, asked);
    }
    let held = &s.data.stats_reads;
    let ends = held
        .speeds_end
        .filter(|_| !chats.is_empty())
        .map(|at| at.saturating_duration_since(now));
    let wait = held.reads.wait(now, every).into_iter().chain(ends).min();
    (changed, wait)
}

/// Writes the chats' speeds that changed. Says whether one did.
fn publish_speeds(data: &mut Data, now: Instant) -> bool {
    let kept = chat_speed::KEPT;
    let held = &mut data.stats_reads;
    let next: chat_speed::Speeds = held
        .reads
        .last(now, kept)
        .flat_map(|(place, reply)| chat_speed::speeds(place, reply))
        .collect();
    held.speeds_end = held.reads.last_ends(now, kept).map(|left| now + left);
    let mut changed = false;
    ShownBy::apply(&mut data.chat_speeds, |held| {
        let keys: Vec<ChatModel> = held
            .keys()
            .chain(next.keys().filter(|key| !held.contains_key(*key)))
            .filter(|key| held.get(*key) != next.get(*key))
            .cloned()
            .collect();
        changed = !keys.is_empty();
        if changed {
            *held = next;
        }
        Change::Keys(keys)
    });
    changed
}

/// Writes the words that changed. Says whether one of them is in sight.
fn publish(data: &mut Data, spans: &[Span]) -> bool {
    let reads = &data.stats_reads.reads;
    let mut changed = false;
    let view = rules::view(reads);
    Shown::apply(&mut data.stats, |held| {
        let differs = *held != view;
        if differs {
            *held = view;
            changed = true;
        }
        differs
    });
    for span in Span::ALL {
        let details = rules::details(reads, span, Shown::peek(&data.model_names));
        ShownBy::apply_key(&mut data.stats_details, &span, |held| {
            let held = held.entry(span).or_default();
            let differs = *held != details;
            if differs {
                *held = details;
                changed |= spans.contains(&span);
            }
            differs
        });
    }
    changed && !spans.is_empty()
}

fn ask(s: &mut App, ask: Ask) {
    let Some(live) = Shown::peek(&s.live).as_ref() else {
        return;
    };
    let conn = match &ask.place {
        Place::Here => live.here_conn(),
        Place::Paired(computer) => Shown::peek(&s.data.computer_bindings)
            .get(computer)
            .and_then(|binding| super::computer_lists::paired_conn(&s.data, binding)),
    };
    let send = s.data.stats_reads.send.clone();
    let wake = live.poll_waker();
    let (place, ticket) = (ask.place.clone(), ask.ticket);
    let call = live.runtime.spawn(async move {
        let answer = match conn {
            Some(conn) => wire::read(&conn).await,
            None => Err(wire::failure(
                &alfonso_core::wire::no_link(),
                ask.place == Place::Here,
            )),
        };
        if send.send((ask, answer)).is_ok() {
            wake();
        }
    });
    s.data
        .stats_reads
        .calls
        .insert(place, (ticket, call.abort_handle()));
}

/// Shows what `answers` say, for a picture, which connects to nothing: each
/// computer by its name, or by none for one with no name yet, with what it
/// answered, or none for one that can't be reached. The first is this one.
pub(crate) fn scene(s: &mut App, answers: Vec<(Option<&str>, Option<Reply>)>) {
    let place = |at: usize| match at {
        0 => Place::Here,
        at => Place::Paired(at.to_string()),
    };
    let mut reads = Reads::default();
    reads.follow(
        answers
            .iter()
            .enumerate()
            .map(|(at, (name, answer))| Computer {
                place: place(at),
                name: name.map(str::to_owned),
                link: if answer.is_some() {
                    Link::Up(1)
                } else {
                    Link::Down
                },
            })
            .collect(),
    );
    let now = Instant::now();
    for asked in reads.begin(now, |_| Some(EVERY)) {
        let answer = answers
            .iter()
            .enumerate()
            .find(|(at, _)| place(*at) == asked.place)
            .and_then(|(_, (_, answer))| answer.clone())
            .expect("only a computer that answers is asked");
        reads.finish(&asked, Ok(answer), now);
    }
    s.data.stats_reads.reads = reads;
    publish(&mut s.data, &[]);
    publish_speeds(&mut s.data, now);
}

/// What the pane shows of the window it picked.
pub(crate) fn details(data: &Data, span: Span) -> Option<&Details> {
    ShownBy::of(&data.stats_details, &span).get(&span)
}

/// What the pane always shows.
pub(crate) fn view(data: &Data) -> &View {
    &data.stats
}

#[cfg(all(test, tests_in = "source"))]
mod tests;
