//! Agree and Try again, the room's two writes that act on something the
//! pane shows: a post the room stores, or a request the person sent that
//! may not have gone through. What a press acts on is held as the window
//! showed it: the room as the pane showed it ([`JoinOffer`]), and the post
//! the room stores under its number, or the kept request with its id and
//! parameters and the control that offered it again. The press goes
//! through [`screen_reader::perform`], which passes the input gate once and
//! first asks the computer to confirm a press that may not be the person's
//! own; the write goes only while the window still offers it as it was
//! pressed.

use std::cell::Cell;

use alfonso_core::gate::{Operation, Press};
use alfonso_core::model::Model;
use alfonso_core::panes::room::{self as rules, posting};
use alfonso_core::wire::Op;
use alfonso_core::wire::rooms::{Happening, PendingSend, Room, RoomEvent, RoomRead, signal_params};
use rune::Tx;
use serde_json::Value;

use super::super::{JoinOffer, host_room, shared};
use crate::dialog::room::PANE as DIALOG;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, WindowId};
use crate::views::Component;

/// The name the input gate logs a refused press under, and the words the
/// computer check shows, for each write here. Neither names the post, the
/// request or the room.
const AGREE: (&str, &str) = ("room-agree", "Agree with the selected room post");
const RETRY_POST: (&str, &str) = ("room-retry-post", "Retry the selected room post");
const RETRY_AGREEMENT: (&str, &str) = ("room-retry-agreement", "Retry the selected room agreement");

/// The room a pane showed when one of its controls was drawn or pressed.
#[derive(Clone)]
struct Showing {
    pane: u64,
    room: JoinOffer,
}

/// The room pane `pane` of the window `owner` shows now, while the pane is
/// drawn: on its page with no dialog over it, or as the room's own dialog.
fn shown_room(s: &App, owner: WindowId, pane: u64) -> Option<&Room> {
    if pane == DIALOG {
        crate::dialog::room::opened(s, owner)?;
    } else if s.windows.get(owner).dialog.is_some()
        || !s.shown_panes(owner).contains(&(pane, Component::Room))
        || rules::before_room(&s.data.rooms, true).is_some()
    {
        return None;
    }
    host_room(s, owner, pane)
}

/// The room the window `owner` shows where `at` was pressed, if it is still
/// the room as shown and no menu is open over the window.
fn still_shown<'a>(s: &'a App, owner: WindowId, at: &Showing) -> Option<&'a Room> {
    if s.windows.get(owner).menu.is_some() {
        return None;
    }
    shown_room(s, owner, at.pane).filter(|room| at.room.matches(room))
}

/// `at`'s room as `data` holds it, found by its id alone.
fn room_in<'a>(data: &'a Data, at: &Showing) -> Option<&'a Room> {
    let id = at.room.id.as_str();
    if at.pane == DIALOG {
        data.rooms.rows.get(id)
    } else {
        data.selected_room(Some(id)).filter(|room| room.id == id)
    }
}

/// The versions of what decides which room a window shows: the rooms, the
/// rooms still being created, and a room kept while it is repaired.
fn versions(data: &Data) -> (u64, u64, u64) {
    (
        Shown::version(&data.rooms),
        Shown::version(&data.room_pending_creates),
        Shown::version(&data.repairing_room),
    )
}

/// Whether a press at `at` still holds after one change from the
/// connection, before the model is built again. When the rooms change, the
/// room the window's pick `held` comes to (or a room dialog's own room)
/// must still be the room as shown. `holds` then looks at that room's own
/// posts and kept requests, which no version says changed; it costs a look
/// up by number or id.
fn arrival(
    at: Showing,
    held: Option<String>,
    data: &Data,
    holds: impl Fn(&Data, &Room) -> bool + 'static,
) -> impl FnMut(&Data, &Model) -> bool + 'static {
    let mut seen = versions(data);
    move |data: &Data, _: &Model| {
        let now = versions(data);
        if now != seen {
            seen = now;
            let picked = if at.pane == DIALOG {
                data.rooms.rows.get(&at.room.id)
            } else {
                let picked = data.selected_room(held.as_deref());
                picked.filter(|_| rules::before_room(&data.rooms, true).is_none())
            };
            if !picked.is_some_and(|room| room.id == at.room.id && at.room.matches(room)) {
                return false;
            }
        }
        room_in(data, &at).is_some_and(|room| holds(data, room))
    }
}

/// What the room's posts hold of `room`, once read.
fn read_of<'a>(data: &'a Data, room: &str) -> Option<&'a RoomRead> {
    data.room_feed(room).read.as_ref()?.as_ref().ok()
}

/// Where post `seq` stands among `read`'s events, and its event.
fn post_at(read: &RoomRead, seq: u64) -> Option<(usize, &RoomEvent)> {
    let at = read
        .events
        .binary_search_by_key(&seq, |event| event.seq)
        .ok()?;
    let event = &read.events[at];
    matches!(event.what, Happening::Post { .. }).then_some((at, event))
}

/// Whether two events are the same post: the number, the request it came
/// with, when, by whom, and what it says. Where Prefrontal delivered a post
/// that mentions the person is left out, as it is no part of the post.
fn same_post(held: &RoomEvent, shown: &RoomEvent) -> bool {
    held.seq == shown.seq
        && held.send_id == shown.send_id
        && held.at == shown.at
        && held.author == shown.author
        && held.what == shown.what
}

/// The window `which`'s room pick, which the room its panes show follows.
fn held(s: &App, which: WindowId) -> Option<String> {
    s.windows
        .get(which)
        .panes
        .room_list
        .held()
        .map(str::to_owned)
}

/// A stored post Agree was drawn or pressed for, as the window showed it.
#[derive(Clone)]
pub(in crate::panes::room_posts) struct Agreement {
    at: Showing,
    /// The post's event, as the room stores it under its number.
    event: RoomEvent,
    /// Whether the person had agreed with the post when last looked at, and
    /// the version of the room feeds that look was made at.
    agreed: Cell<Option<(u64, bool)>>,
}

impl Agreement {
    /// Stored post `seq` as the room pane `pane` of the window `which`
    /// shows it now, whether or not the person may agree with it. It reads
    /// only what the pane draws from, so the pane can hold it as drawn.
    pub(in crate::panes::room_posts) fn of(
        s: &App,
        which: WindowId,
        pane: u64,
        seq: u64,
    ) -> Option<Self> {
        let room = host_room(s, which, pane)?;
        let (_, event) = post_at(read_of(&s.data, &room.id)?, seq)?;
        Some(Self {
            at: Showing {
                pane,
                room: JoinOffer::of(room),
            },
            event: event.clone(),
            agreed: Cell::new(None),
        })
    }

    /// The number the room stores the post under.
    pub(in crate::panes::room_posts) fn seq(&self) -> u64 {
        self.event.seq
    }

    /// The id of the room the post is in.
    pub(in crate::panes::room_posts) fn room(&self) -> &str {
        &self.at.room.id
    }

    /// The agreement the window `owner` offers for the post now, if it
    /// still shows the room and the post as they were shown.
    pub(in crate::panes::room_posts) fn current(
        &self,
        s: &App,
        owner: WindowId,
    ) -> Option<Operation> {
        let room = still_shown(s, owner, &self.at)?;
        self.holds(&s.data, room)
            .then(|| posting::agree(&room.id, self.event.seq))
    }

    /// Whether `room`, as `data` holds it, is still the room as shown, the
    /// person may still agree in it, and its post under the number is still
    /// the post shown, not yet agreed with, from this computer or another.
    fn holds(&self, data: &Data, room: &Room) -> bool {
        let seq = self.event.seq;
        if !self.at.room.matches(room)
            || !posting::offers_agree(room)
            || shared::blocked_in(data, room)
            || posting::agreeing(data.room_writes.pending(&room.id)).any(|kept| kept == seq)
        {
            return false;
        }
        let Some(read) = read_of(data, &room.id) else {
            return false;
        };
        post_at(read, seq).is_some_and(|(at, event)| {
            same_post(event, &self.event) && !self.agreed_in(data, read, at)
        })
    }

    /// Whether the room's posts show the person's own agreement with the
    /// post at `at` in `read`. Such an agreement comes after the post, and
    /// is looked for again only once a room feed changed.
    fn agreed_in(&self, data: &Data, read: &RoomRead, at: usize) -> bool {
        let version = data.room_feeds_version();
        if let Some((seen, agreed)) = self.agreed.get()
            && seen == version
        {
            return agreed;
        }
        let seq = self.event.seq;
        let agreed = read.events[at + 1..].iter().any(|event| {
            matches!(
                &event.what,
                Happening::Signal { kind, target: Some(target), .. }
                    if kind == posting::AGREE && *target == seq
            ) && event
                .author
                .as_ref()
                .is_some_and(|author| author.identity.harness == rules::PERSON)
        });
        self.agreed.set(Some((version, agreed)));
        agreed
    }
}

/// Agrees with `offer`'s post as the person, on the press that the control
/// `counted` counts in its run of clicks. A press on a post the window no
/// longer offers Agree for, as it showed it, does nothing and isn't
/// counted. The person's own pointer or keyboard agrees at once; any other
/// press first asks the computer check, and the agreement goes once that is
/// confirmed, if the window still shows the same post in the same room and
/// the person hasn't agreed with it since. The agreement's send id is made
/// only when it goes.
pub(in crate::panes::room_posts) fn agree(
    s: &mut App,
    tx: &mut Tx,
    counted: &str,
    offer: Agreement,
) {
    let window = s.windows.id_of(tx.window_key());
    if offer.current(s, window).is_none() {
        return;
    }
    let press = s.press_kind(counted, tx);
    agree_pressed(s, tx, press, offer);
}

/// [`agree`] on a press whose kind is `press`. A press is counted once, so a
/// control that looked at the kind before it acts passes it on.
pub(in crate::panes::room_posts) fn agree_pressed(
    s: &mut App,
    tx: &mut Tx,
    press: Press,
    offer: Agreement,
) {
    let window = s.windows.id_of(tx.window_key());
    let looked = offer.clone();
    let arrival = arrival(
        offer.at.clone(),
        held(s, window),
        &s.data,
        move |data, room| looked.holds(data, room),
    );
    let (room, seq) = (offer.room().to_owned(), offer.event.seq);
    screen_reader::perform(
        s,
        tx,
        AGREE.0,
        AGREE.1.into(),
        press,
        Target::new(move |s: &App, owner| offer.current(s, owner), arrival),
        move |s, _| {
            let (_, send_id) = alfonso_core::wire::attempt();
            s.room_send(
                Op::CoreRoomSignal,
                signal_params(&room, posting::AGREE, Some(seq), &send_id),
            );
        },
    );
}

/// The control that offered a kept post or agreement again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::panes::room_posts) enum Again {
    /// The mark of a post that waits for its module: Try now.
    Mark,
    /// Try again under a post or agreement that may not have arrived.
    Button,
}

/// The control that offers kept request `pending` again, as the pane draws
/// it, while the request may go again now. A post among the room's posts
/// shows a shared room's own status in place of its mark, and offers
/// neither then.
fn offered(data: &Data, pending: &PendingSend) -> Option<Again> {
    if !pending.may_retry() {
        return None;
    }
    let feed = data.room_feed(&pending.room);
    if pending.op == Op::CoreRoomPost
        && matches!(feed.read, Some(Ok(_)))
        && rules::shared::shared_post(
            feed,
            data.room_writes.pending(&pending.room),
            &pending.id,
            &data.room_dismissals,
        )
        .is_some()
    {
        return None;
    }
    match posting::post_mark(pending) {
        Some(mark) => (mark.press == posting::MarkPress::TryNow).then_some(Again::Mark),
        None => posting::sending_status(&pending.state)
            .retry
            .then_some(Again::Button),
    }
}

/// A kept post or agreement offered again, as the window showed it: the
/// request's id, operation and parameters, and the control that offered it.
#[derive(Clone)]
pub(in crate::panes::room_posts) struct Retry {
    at: Showing,
    id: String,
    op: Op,
    params: Value,
    again: Again,
}

impl Retry {
    /// Kept request `id` to `room`, which the room pane `pane` of the window
    /// `which` shows now, offered again by the control `again`.
    pub(in crate::panes::room_posts) fn of(
        s: &App,
        which: WindowId,
        pane: u64,
        room: &str,
        id: &str,
        again: Again,
    ) -> Option<Self> {
        let shown = host_room(s, which, pane).filter(|shown| shown.id == room)?;
        let pending = s
            .data
            .room_writes
            .pending(room)
            .iter()
            .find(|pending| pending.id == id)?;
        Some(Self {
            at: Showing {
                pane,
                room: JoinOffer::of(shown),
            },
            id: id.to_owned(),
            op: pending.op,
            params: pending.params.clone(),
            again,
        })
    }

    /// The same request the window `owner` offers again now, if it still
    /// shows the room as shown and offers the request by the same control.
    fn current(&self, s: &App, owner: WindowId) -> Option<Operation> {
        let room = still_shown(s, owner, &self.at)?;
        self.kept(&s.data, room).map(posting::retry_pending)
    }

    /// The kept request in `room`, as `data` holds it, while `room` is the
    /// room as shown and the request is the same one, offered again by the
    /// same control.
    fn kept<'a>(&self, data: &'a Data, room: &Room) -> Option<&'a PendingSend> {
        if !self.at.room.matches(room) {
            return None;
        }
        data.room_writes
            .pending(&room.id)
            .iter()
            .find(|pending| pending.id == self.id)
            .filter(|pending| {
                pending.op == self.op
                    && pending.params == self.params
                    && offered(data, pending) == Some(self.again)
            })
    }
}

/// Sends `offer`'s kept request again, as it first went and under its first
/// id, on the press that the control `counted` counts in its run of clicks.
/// A press on a request the window no longer offers again does nothing and
/// isn't counted. The person's own pointer or keyboard sends it at once;
/// any other press first asks the computer check, and it goes once that is
/// confirmed, if the window still offers it again by the same control.
/// Anything that changes the request in between, such as the app sending
/// it again by itself, ends the check, even if it comes to wait again.
pub(in crate::panes::room_posts) fn retry(s: &mut App, tx: &mut Tx, counted: &str, offer: Retry) {
    let window = s.windows.id_of(tx.window_key());
    if offer.current(s, window).is_none() {
        return;
    }
    let press = s.press_kind(counted, tx);
    let (control, summary) = if offer.op == Op::CoreRoomPost {
        RETRY_POST
    } else {
        RETRY_AGREEMENT
    };
    let looked = offer.clone();
    let arrival = arrival(
        offer.at.clone(),
        held(s, window),
        &s.data,
        move |data, room| looked.kept(data, room).is_some(),
    );
    let (room, id) = (offer.at.room.id.clone(), offer.id.clone());
    screen_reader::perform(
        s,
        tx,
        control,
        summary.into(),
        press,
        Target::new(move |s: &App, owner| offer.current(s, owner), arrival),
        move |s, _| s.room_retry(&room, &id),
    );
}
