//! A session's context as boxes sized by tokens, an Alfonso's or a quick
//! session's. Core chooses the boxes, their words and the cursor's order;
//! the pane draws and handles input.

use std::collections::HashMap;
use std::sync::Arc;

use alfonso_core::panes::context_map::{self as map, Readings, Room, Shown};
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::quick_chat::QuickChatKey;
use rune::{Key, KeyEvent, Mods, Tx, el};

use super::{About, Drawn, GUTTER, HEAD};
use crate::holder::pane_key;
use crate::source::quick_sessions::readers::Reading;
use crate::state::{App, InWindow, Which, WindowId};
use crate::views::{Component, NodeView};

mod draw;
#[cfg(test)]
mod tests;

/// Each pane keeps its switches when it goes to another session, but the
/// pointed-at and picked boxes do not stand for anything in the new session.
pub struct State {
    panes: HashMap<u64, Selection>,
    scale: f32,
}

impl Default for State {
    fn default() -> Self {
        Self {
            panes: HashMap::new(),
            scale: 1.,
        }
    }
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

    /// Whether `scale` is the scale already kept, so `scale` would change
    /// nothing.
    pub(crate) fn keeps_scale(&self, scale: f32) -> bool {
        self.scale == scale
    }

    pub(crate) fn scale(&mut self, scale: f32) -> bool {
        std::mem::replace(&mut self.scale, scale) != scale
    }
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
                transcript: s.data.transcript(&home),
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
        transcript: host.transcript(chat),
        states: reading.and_then(|reading| reading.states(chat)),
    })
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
    let prior = s.panes.context_map.panes.get(&pane);
    let mut state = prior
        .map(|selection| selection.map.clone())
        .unwrap_or_default();
    let retarget = prior.and_then(|selection| selection.session.as_ref()) != session.as_ref();
    if retarget {
        state.clear_box();
    }
    let mut drawn = match super::room(pane) {
        Some(size) => match map::show(
            &state,
            reading(s, s.id(), about, session.as_ref()),
            Room {
                size,
                head: HEAD,
                gutter: GUTTER,
            },
            s.fleet_model().now,
            s.zone(),
        ) {
            Shown::Notice(line) => {
                super::notice_headed(s, pane, Component::ContextMap, &line, headed)
            }
            Shown::Map(mut map) => {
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
                        *map,
                        &draw::Around {
                            pane,
                            about: Arc::new(about.clone()),
                            session: Arc::new(session.clone().expect("a map has a named session")),
                            scale: s.panes.context_map.scale,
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
        drawn.body = drawn.body.on_layout_tx(move |s: &mut App, _, _| {
            s.panes.context_map.retarget(pane, session.clone());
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
    let state = s.panes.context_map.retarget(pane, session.clone());
    let by = match &ev.key {
        Key::Enter => {
            let agent = match about {
                About::Agent(agent) => agent,
                About::Quick(_, at) => {
                    let picked = navigation(s, which, pane, about, session.as_ref())
                        .and_then(|map| s.panes.context_map.panes[&pane].map.picked(&map));
                    return picked.is_some_and(|map::MessageTarget(message)| {
                        crate::chat::quick::reveal(s, *at, pane, &message, tx)
                    });
                }
            };
            if !open_picked(s, tx.window_key(), pane, agent) {
                return false;
            }
            crate::chat::pane::show_requested(s, tx);
            return true;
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
        s.panes
            .context_map
            .retarget(pane, session)
            .step(&navigation, by);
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
    let picks = &s.panes.context_map.panes.get(&pane)?.map;
    // Cursor order covers even the boxes too small to paint. It does not
    // depend on the pane's measured size, which is only available in a draw.
    let room = Room {
        size: [0., 0.],
        head: HEAD,
        gutter: GUTTER,
    };
    match map::show(
        picks,
        reading(s, which, about, session),
        room,
        s.fleet_model().now,
        s.zone(),
    ) {
        Shown::Map(map) => Some(map.navigation),
        Shown::Notice(_) => None,
    }
}

pub(crate) fn open_picked(s: &mut App, which: impl Which, pane: u64, agent: &str) -> bool {
    let which = s.windows.id_of(which);
    let about = About::Agent(agent.to_owned());
    let session = session(s, &about);
    let Some(navigation) = navigation(s, which, pane, &about, session.as_ref()) else {
        return false;
    };
    let Some(map::MessageTarget(id)) = s.panes.context_map.panes[&pane].map.picked(&navigation)
    else {
        return false;
    };
    s.windows
        .get_mut(which)
        .chat_reveals
        .insert(agent.to_string(), id);
    if s.show_tab(None, pane, Component::Chat) {
        s.sync_chat_panes(which);
    }
    true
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
    s.panes.context_map.retarget(pane, session).pick(index);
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
    let session = session(s, &About::Agent(agent.clone()));
    if session.as_ref() == Some(expected) {
        s.panes.context_map.retarget(pane, session).pick(index);
        if open_picked(s, tx.window_key(), pane, &agent) {
            crate::chat::pane::show_requested(s, tx);
        }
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
    let state = s.panes.context_map.retarget(pane, session.clone());
    if kind {
        state.toggle_grouping();
    }
    if conversation {
        state.toggle_conversation();
    }
    if picked {
        step(s, s.windows.first_id(), pane, &about, session, 1);
    }
}

/// Picks box `index` of the quick session's map in `pane`, as the arrow keys
/// reach it.
#[cfg(test)]
pub(crate) fn pick_for_test(s: &mut App, pane: u64, index: usize) {
    let selection = s.panes.context_map.panes.get_mut(&pane);
    selection.expect("the map is drawn").map.pick(index);
}
