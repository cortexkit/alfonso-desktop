//! A session's context as boxes sized by tokens, an Alfonso's or a quick
//! session's. Core chooses the boxes, their words and the cursor's order;
//! the pane draws and handles input.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use alfonso_chat::list::messages::Messages;
use alfonso_core::panes::context_map::{self as map, Content, Readings, Room};
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::Key as ChatKey;
use rune::{Key, KeyEvent, Mods, Tx, el};

use super::{About, Drawn, GUTTER, HEAD};
use crate::chat::going::{self, Request, Ring, Stand, Target};
use crate::chat::subject::Subject;
use crate::holder::pane_key;
use crate::shown::ShownBy;
use crate::source::quick_sessions::area;
use crate::source::quick_sessions::readers::Reading;
use crate::state::chat_screens::{Spot, SpotPlace};
use crate::state::{App, InWindow, Which, WindowId};
use crate::views::{Component, NodeView};

mod draw;
#[cfg(test)]
mod tests;

/// What the maps of one window's panes show. Each pane keeps its switches when
/// it goes to another session, but the pointed-at and picked boxes do not
/// stand for anything in the new session.
#[derive(Default)]
pub struct State {
    panes: HashMap<u64, Selection>,
}

/// Whose messages a map's boxes are: an Alfonso's session as Magic Context
/// names it, or a quick session, by its whole key.
#[derive(Clone, Debug, PartialEq)]
enum Mapped {
    Session(SessionRef),
    Quick(QuickChatKey),
}

#[derive(Default)]
struct Selection {
    session: Option<Mapped>,
    map: map::State,
    /// The boxes with their names, until something they are made from changes.
    kept: RefCell<Option<(MadeFrom, Made)>>,
}

type Made = Rc<Result<Content, String>>;

/// What tells the readings a map's boxes were made from from later ones.
#[derive(PartialEq)]
struct MadeFrom {
    session: Mapped,
    messages: Option<u64>,
    /// The versions of the stores that hold what Magic Context said.
    said: [u64; 3],
}

impl State {
    fn retarget(&mut self, pane: u64, session: Option<Mapped>) -> &mut map::State {
        let selection = self.panes.entry(pane).or_default();
        if selection.session != session {
            selection.session = session;
            selection.map.clear_box();
        }
        &mut selection.map
    }

    /// Lets go of the panes `gone` names.
    pub(crate) fn forget(&mut self, gone: impl Fn(u64) -> bool) {
        self.panes.retain(|pane, _| !gone(*pane));
    }

    fn change(&mut self, pane: u64, session: &Mapped, edit: impl FnOnce(&mut map::State)) {
        if let Some(selection) = self
            .panes
            .get_mut(&pane)
            .filter(|state| state.session.as_ref() == Some(session))
        {
            edit(&mut selection.map);
        }
    }
}

/// The maps of the window `which`.
fn maps(s: &mut App, which: impl Which) -> &mut State {
    &mut s.windows.get_mut(which).panes.context_map
}

/// What pane `pane` of the window `which` has picked and switched.
fn picks(s: &App, which: impl Which, pane: u64) -> Option<&map::State> {
    let held = s.windows.get(which).panes.context_map.panes.get(&pane)?;
    Some(&held.map)
}

fn reading<'a>(
    s: &'a App,
    which: WindowId,
    about: &About,
    session: Option<&'a Mapped>,
) -> Readings<'a> {
    let agent = match about {
        About::Agent(agent) => agent,
        About::Quick(chat, _) => return quick_reading(s, which, chat),
    };
    if s.sample() {
        Readings::Sample
    } else if let Some(home) = s.data.chat_of(agent) {
        match session {
            Some(Mapped::Session(name)) => Readings::Session(map::Session {
                breakdown: s.data.breakdown(name),
                meta: s.data.meta(name),
                messages: messages(s, &home),
                states: s.data.map_state(name),
            }),
            _ => Readings::AwaitingRunner,
        }
    } else {
        Readings::NoSession(s.data.no_session(agent))
    }
}

/// What was read of quick session `chat` alone, from its own stores. What
/// was read before stays shown while it can't be read again; with nothing
/// read, the map says the session can't be.
fn quick_reading<'a>(s: &'a App, which: WindowId, chat: &QuickChatKey) -> Readings<'a> {
    let host = &s.data.quick_sessions;
    let reading = host.readers.of(chat);
    let breakdown = reading.and_then(Reading::breakdown);
    if !matches!(breakdown, Some(Ok(_)))
        && let Some(why) = super::out_of_reach(s, which)
    {
        return Readings::NoSession(why.to_owned());
    }
    Readings::Session(map::Session {
        breakdown,
        meta: reading.and_then(Reading::meta),
        messages: messages(s, &chat.listed()),
        states: reading.and_then(|reading| reading.states(chat)),
    })
}

/// The messages of the chat's end, back to where the maps asked for them. None
/// of a chat that no app may read.
fn messages<'a>(s: &'a App, chat: &ChatKey) -> Option<&'a Messages> {
    if s.data.chat_list_is_forbidden(chat) {
        return None;
    }
    s.data.messages(chat, None)
}

/// What the map in `pane` shows, made anew only when what it is made from
/// changed.
fn content(s: &App, which: WindowId, pane: u64, about: &About, session: Option<&Mapped>) -> Made {
    let readings = reading(s, which, about, session);
    let made_from = match (&readings, session) {
        (Readings::Session(read), Some(session)) => Some(MadeFrom {
            session: session.clone(),
            messages: read.messages.map(Messages::version),
            said: match session {
                Mapped::Session(_) => [
                    ShownBy::version(&s.data.breakdowns),
                    ShownBy::version(&s.data.metas),
                    ShownBy::version(&s.data.map_states),
                ],
                Mapped::Quick(_) => [s.data.quick_sessions.readers.version(), 0, 0],
            },
        }),
        _ => None,
    };
    let selection = s.windows.get(which).panes.context_map.panes.get(&pane);
    let (Some(made_from), Some(selection)) = (made_from, selection) else {
        return Rc::new(map::content(readings));
    };
    let mut kept = selection.kept.borrow_mut();
    if let Some((from, made)) = &*kept
        && *from == made_from
    {
        return made.clone();
    }
    let made = Rc::new(map::content(readings));
    *kept = Some((made_from, made.clone()));
    made
}

/// Says what every map in sight reads: its chat's end, and from there back as
/// far as the messages are still in the context.
pub(crate) fn say_reads(s: &mut App) {
    let mut maps: Vec<(Spot, Mapped, ChatKey)> = Vec::new();
    for window in s.windows.ids() {
        let root = &s.view_of(window).root;
        let page = s
            .panes_in_sight(window)
            .into_iter()
            .filter_map(|(pane, component)| {
                let (_, agent) = root.pane_subject(pane)?;
                Some((pane, component, About::Agent(agent.to_owned())))
            });
        let visit = area::visit(s, window);
        let quick = visit.into_iter().flat_map(|visit| {
            let panes = visit.tree().panes().into_iter();
            panes.map(|(pane, component)| {
                let about = About::Quick(visit.shown.chat.clone(), visit.at());
                (pane, component, about)
            })
        });
        for (pane, component, about) in page.chain(quick) {
            if component != Component::ContextMap {
                continue;
            }
            let chat = match &about {
                About::Agent(agent) => s.data.chat_of(agent),
                About::Quick(chat, _) => Some(chat.listed()),
            };
            if let (Some(mapped), Some(chat)) = (session(s, &about), chat) {
                let place = SpotPlace::Reader(pane);
                maps.push((Spot { window, place }, mapped, chat));
            }
        }
    }
    let tops = &mut s.chat_screens.map_tops;
    tops.retain(|chat, _| maps.iter().any(|(_, _, shown)| shown == chat));
    for (spot, mapped, chat) in maps {
        let between = back_to(s, &mapped, &chat);
        if let Mapped::Quick(quick) = &mapped {
            let link = crate::source::reach::quick_chat_link(s, quick);
            s.chat_screens.quick(quick, link);
        }
        // Once it needs a part of the chat, that has to stay.
        s.chat_screens.reads(spot, chat, None, between, false);
    }
}

/// The first and the last entry a map needs. The chat's list then reads what
/// comes next above the first. It stays where it is until every message below
/// it is known to be in the context, and none of them summarized.
fn back_to(s: &mut App, mapped: &Mapped, chat: &ChatKey) -> Option<(String, String)> {
    let messages = ShownBy::peek(&s.data.chat_messages).of(chat, None)?;
    let needs = match mapped {
        Mapped::Session(session) => {
            ShownBy::quiet(&mut s.data.map_states).needs_older(session, messages)
        }
        Mapped::Quick(quick) => {
            let readers = &mut s.data.quick_sessions.readers;
            readers.map_wants_older(quick, messages)
        }
    };
    let tops = &mut s.chat_screens.map_tops;
    if needs && let Some(first) = messages.all().first() {
        tops.insert(chat.clone(), first.message_id.clone());
    }
    let (top, _) = messages.entries_of(tops.get(chat)?)?;
    let (_, end) = messages.entries_of(&messages.all().last()?.message_id)?;
    Some((top.to_owned(), end.to_owned()))
}

fn session(s: &App, about: &About) -> Option<Mapped> {
    match about {
        About::Agent(agent) => (!s.sample())
            .then(|| s.data.chat_of(agent))
            .flatten()
            .and_then(|home| s.data.runners.context_ref(home))
            .map(Mapped::Session),
        About::Quick(chat, _) => Some(Mapped::Quick(chat.clone())),
    }
}

/// The key of the part of pane `pane` that scrolls: its legend's rows.
pub(super) fn scroll_key(pane: u64) -> String {
    format!("context-map-legend-rows-{pane}")
}

pub(super) fn pane(s: &InWindow, pane: u64, about: &About, headed: bool) -> Option<Drawn> {
    let session = session(s, about);
    let prior = s.window().panes.context_map.panes.get(&pane);
    let mut state = prior
        .map(|selection| selection.map.clone())
        .unwrap_or_default();
    let retarget = prior.and_then(|selection| selection.session.as_ref()) != session.as_ref();
    if retarget {
        state.clear_box();
    }
    let mut drawn = match super::room(pane) {
        Some(size) => match &*content(s, s.id(), pane, about, session.as_ref()) {
            Err(line) => super::notice_headed(s, pane, Component::ContextMap, line, headed),
            Ok(content) => {
                let room = Room {
                    size,
                    head: HEAD,
                    gutter: GUTTER,
                };
                let mut map = map::show(&state, content, room, s.fleet_model().now, s.zone());
                // The picked block keeps its pick, and shows its ring only
                // while the pane holds the keyboard.
                for tile in &mut map.boxes {
                    if tile.picked && !super::shows_ring(s, pane) {
                        tile.picked = false;
                    }
                }
                Drawn {
                    recessed: false,
                    column: None,
                    body: draw::map(
                        map,
                        &draw::Around {
                            pane,
                            about: Arc::new(about.clone()),
                            session: Arc::new(session.clone().expect("a map has a named session")),
                            legend: &|rows| {
                                super::noting_scroll(rows, s, pane, Component::ContextMap, about)
                            },
                            p: &s.palette,
                        },
                    ),
                    count: None,
                    bare: false,
                    trailing: None,
                }
            }
        },
        None => Drawn {
            recessed: false,
            column: None,
            body: el(),
            count: None,
            bare: false,
            trailing: None,
        },
    };
    if retarget {
        let window = s.id();
        drawn.body = drawn.body.on_layout_tx(move |s: &mut App, _, _| {
            // The last frame of a window that has just closed is laid out too.
            if let Some(own) = s.windows.live_mut(window) {
                own.panes.context_map.retarget(pane, session.clone());
            }
        });
    }
    Some(drawn)
}

pub(super) fn key(s: &mut App, pane: u64, about: &About, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    let which = s.windows.id_of(tx.window_key());
    let session = session(s, about);
    let state = maps(s, which).retarget(pane, session.clone());
    let by = match &ev.key {
        Key::Enter => {
            let agent = match about {
                About::Agent(agent) => agent,
                About::Quick(_, at) => {
                    let picked = navigation(s, which, pane, about, session.as_ref())
                        .and_then(|map| picks(s, which, pane)?.picked(&map));
                    return picked.is_some_and(|map::MessageTarget(message)| {
                        crate::chat::quick::reveal(s, *at, pane, &message, tx)
                    });
                }
            };
            return open_picked(s, which, pane, agent, Some(tx));
        }
        Key::Left | Key::Up => -1,
        Key::Right | Key::Down => 1,
        Key::Home => isize::MIN,
        Key::End => isize::MAX,
        Key::Text(letter) if matches!(letter.as_str(), "h" | "k") => -1,
        Key::Text(letter) if matches!(letter.as_str(), "j" | "l") => 1,
        Key::Text(letter) if letter == "b" => {
            state.toggle_grouping();
            return true;
        }
        Key::Text(letter) if letter == "c" => {
            state.toggle_conversation();
            return true;
        }
        _ => return false,
    };
    if step(s, which, pane, about, session, by) {
        crate::ui::focus(tx, pane_key(pane));
    }
    true
}

fn step(
    s: &mut App,
    which: WindowId,
    pane: u64,
    about: &About,
    session: Option<Mapped>,
    by: isize,
) -> bool {
    if let Some(navigation) = navigation(s, which, pane, about, session.as_ref()) {
        maps(s, which).retarget(pane, session).step(&navigation, by);
        return true;
    }
    false
}

fn navigation(
    s: &App,
    which: WindowId,
    pane: u64,
    about: &About,
    session: Option<&Mapped>,
) -> Option<map::Navigation> {
    let picks = picks(s, which, pane)?;
    // Cursor order covers even the boxes too small to paint. It does not
    // depend on the pane's measured size, which is only available in a draw.
    let room = Room {
        size: [0., 0.],
        head: HEAD,
        gutter: GUTTER,
    };
    let content = content(s, which, pane, about, session);
    let content = content.as_ref().as_ref().ok()?;
    Some(map::show(picks, content, room, s.fleet_model().now, s.zone()).navigation)
}

/// Shows the message the picked box of map `pane` stands for in the chat of
/// `agent`: in the pane itself where the chat is another of its tabs, else in
/// the first pane of the window that shows that chat. A press gives its `tx`
/// and is there in the frame it is drawn in; a picture has none, and its chat
/// goes there with the next poll. Returns whether a box was picked.
pub(crate) fn open_picked(
    s: &mut App,
    which: impl Which,
    pane: u64,
    agent: &str,
    tx: Option<&mut Tx>,
) -> bool {
    let window = s.windows.id_of(which);
    let about = About::Agent(agent.to_owned());
    let session = session(s, &about);
    let Some(navigation) = navigation(s, window, pane, &about, session.as_ref()) else {
        return false;
    };
    let Some(map::MessageTarget(id)) =
        picks(s, which, pane).and_then(|picks| picks.picked(&navigation))
    else {
        return false;
    };
    if s.show_tab(window, pane, Component::Chat) {
        s.sync_chat_panes(window);
    }
    let shows_chat = |(shown, component): &(u64, Component)| *shown == pane && component.is_chat();
    let chat = if s.shown_panes(window).iter().any(shows_chat) {
        Some(pane)
    } else {
        going::chat_pane(s, window, agent)
    };
    let Some(pane) = chat else {
        return true;
    };
    let request = Request {
        window,
        pane,
        subject: Subject::Alfonso(agent.to_owned()),
        target: Target::Message(id),
        stand: Stand::Top,
        ring: Ring::Stays,
    };
    match tx {
        Some(tx) => {
            going::go(s, request, tx);
        }
        None => going::ask(s, request),
    }
    true
}

/// Picks box `index` of the map in `pane`, by what it stands for.
fn pick(
    s: &mut App,
    which: WindowId,
    pane: u64,
    about: &About,
    session: Option<Mapped>,
    index: usize,
) {
    // The state goes to the session first: a pane that has not been drawn
    // for it yet has none.
    maps(s, which).retarget(pane, session.clone());
    if let Some(navigation) = navigation(s, which, pane, about, session.as_ref()) {
        let state = maps(s, which).retarget(pane, session);
        state.pick(index, &navigation);
    }
}

/// A press on a box of a quick session's map, drawn in `about`'s visit for
/// `message`: picks the box and shows that message in the session's Chat,
/// whatever the box stands for by now.
fn press_quick_box(
    s: &mut App,
    pane: u64,
    index: usize,
    (about, message): (&About, Option<&str>),
    tx: &mut Tx,
) {
    let About::Quick(_, at) = about else {
        return;
    };
    let which = s.windows.id_of(tx.window_key());
    let drawn_so = crate::source::quick_sessions::area::visit(s, which)
        .is_some_and(|visit| visit.at() == *at && visit.holds(pane));
    if !drawn_so {
        return;
    }
    let session = session(s, about);
    pick(s, which, pane, about, session, index);
    if let Some(message) = message {
        crate::chat::quick::reveal(s, *at, pane, message, tx);
    }
}

/// A tile press picks the box and opens any message it stands for.
fn press_box(s: &mut App, pane: u64, index: usize, expected: &Mapped, tx: &mut Tx) {
    let Some((_, agent)) = s.view_of(tx.window_key()).root.pane_subject(pane) else {
        return;
    };
    let agent = agent.to_string();
    let about = About::Agent(agent.clone());
    let session = session(s, &about);
    if session.as_ref() == Some(expected) {
        let which = s.windows.id_of(tx.window_key());
        pick(s, which, pane, &about, session, index);
        open_picked(s, which, pane, &agent, Some(tx));
    }
}

/// Arranges the choices for a disconnected scene without dispatching any reads.
pub(crate) fn stage(
    s: &mut App,
    pane: u64,
    agent: &str,
    kind: bool,
    conversation: bool,
    picked: bool,
) {
    let about = About::Agent(agent.to_owned());
    let session = session(s, &about);
    let first = s.windows.first_id();
    let state = maps(s, first).retarget(pane, session.clone());
    if kind {
        state.toggle_grouping();
    }
    if conversation {
        state.toggle_conversation();
    }
    if picked {
        step(s, first, pane, &about, session, 1);
    }
}

/// Picks box `index` of the map in `pane` of the window `which`, as the arrow
/// keys do. `about` says whose map the pane shows.
#[cfg(test)]
pub(crate) fn pick_for_test(
    s: &mut App,
    which: impl Which,
    pane: u64,
    about: &About,
    index: usize,
) {
    let session = session(s, about);
    pick(s, s.windows.id_of(which), pane, about, session, index);
}
