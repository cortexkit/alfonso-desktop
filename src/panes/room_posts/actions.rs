//! The room header's commands, and Join under a room's posts. Opening the
//! menu, picking Adjourn to see its question, cancelling and moving about
//! send nothing. Only the press that sends (Join or Leave in the menu, the
//! question's Adjourn, or Join under the posts) is a write: it holds only
//! for the room the pane offered it for, as the pane showed that room, and
//! goes through [`screen_reader::perform`], which passes the input gate once
//! and first asks the computer to confirm a press that may not be the
//! person's own.

use alfonso_core::gate::Operation;
use alfonso_core::model::Model;
use alfonso_core::panes::room::{self as rules, Footer, ROOM_ACTIONS, posting};
use alfonso_core::wire::{Op, rooms::Room};
use rune::Tx;

use super::JoinOffer;
use crate::dialog::{Confirmation, Dialog};
use crate::menu::{Item, Opened};
use crate::shown::Shown;
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, Which, WindowId};
use crate::views::Component;

/// The room header's focusable menu button and the anchor for its menu.
pub fn anchor(pane: u64) -> String {
    format!("room-menu-{pane}")
}

/// Where a pane offered a room command.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Place {
    /// The header's menu; its Adjourn asks a question first.
    Menu,
    /// Join under the room's posts.
    Footer,
}

/// A room command as a pane offered it: the pane, where in it, the command,
/// and the room it was offered for with the facts the pane showed. A press
/// holds only while that pane offers the same command for the same room:
/// never for another room the pane comes to show, even one with the same
/// title.
#[derive(Clone)]
pub(super) struct Offer {
    pub(super) pane: u64,
    pub(super) place: Place,
    pub(super) op: Op,
    pub(super) room: JoinOffer,
}

impl Offer {
    /// Whether `room` is the room offered, as it was offered, and still
    /// offers the command where it was offered. `blocked` says whether the
    /// room's own state keeps Join from under its posts; only that Join
    /// asks it. The header menu has its own rule and doesn't.
    fn offered_by(&self, room: &Room, blocked: impl FnOnce() -> bool) -> bool {
        if !self.room.matches(room) {
            return false;
        }
        let chrome = rules::chrome(room);
        match self.place {
            Place::Menu => chrome.menu && posting::menu(room).any(|item| item.op == self.op),
            Place::Footer => {
                self.op == Op::CoreRoomJoin
                    && matches!(chrome.footer, Footer::Closed { join: true, .. })
                    && !blocked()
            }
        }
    }

    /// The operation the command sends, if the window `owner` still offers
    /// it as it was offered: no dialog or menu over the window, the pane
    /// still on its page (a room dialog offers none of these commands), and
    /// the room the pane shows, by the rules the pane draws by
    /// ([`super::host_room`], [`rules::before_room`]), still this one.
    fn current(&self, s: &App, owner: WindowId) -> Option<Operation> {
        let state = s.windows.get(owner);
        if state.dialog.is_some()
            || state.menu.is_some()
            || self.pane == crate::dialog::room::PANE
            || !s.shown_panes(owner).contains(&(self.pane, Component::Room))
        {
            return None;
        }
        let picked = super::host_room(s, owner, self.pane);
        (rules::before_room(&s.data.rooms, picked.is_some()).is_none()
            && picked.is_some_and(|room| self.offered_by(room, || super::shared::blocked(s, room))))
        .then(|| posting::act(self.op, &self.room.id).operation)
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

/// Whether `offer` still holds after one change from the connection: the
/// room the window's pick `held` comes to must still be the room offered,
/// offering the command, and for Join under the posts its own state must
/// still not block writing. A change to any other room, or to a room's
/// unread count or posts, leaves it holding.
fn arrival(
    offer: Offer,
    held: Option<String>,
    data: &Data,
) -> impl FnMut(&Data, &Model) -> bool + 'static {
    let mut seen = versions(data);
    move |data: &Data, _: &Model| {
        let now = versions(data);
        if now != seen {
            seen = now;
            let picked = data.selected_room(held.as_deref());
            if rules::before_room(&data.rooms, picked.is_some()).is_some()
                || !picked.is_some_and(|room| offer.offered_by(room, || false))
            {
                return false;
            }
        }
        // No version says when a room's own feed changes, so Join under the
        // posts looks at it on every change. The room shown is the one
        // offered here, so it is found by its id alone.
        offer.place == Place::Menu
            || data
                .selected_room(Some(&offer.room.id))
                .is_some_and(|room| !super::shared::blocked_in(data, room))
    }
}

/// The name the input gate logs for each command, and the words the
/// computer check shows for it. Neither names the room.
fn named(op: Op) -> (&'static str, &'static str) {
    match op {
        Op::CoreRoomJoin => ("room-join", "Join the selected room"),
        Op::CoreRoomLeave => ("room-leave", "Leave the selected room"),
        _ => ("room-adjourn", "Adjourn the selected room"),
    }
}

/// The press that sends `offer`'s command, counted in the run of clicks on
/// the control `counted`. The person's own pointer or keyboard sends it at
/// once; any other press first asks the computer check, and the command
/// goes once that is confirmed, if the window still offers it as it was
/// pressed. Each send takes its own send id ([`App::room_act`]), and
/// nothing is ever sent again by itself.
pub(super) fn command(s: &mut App, tx: &mut Tx, counted: &str, offer: Offer) {
    let press = s.press_kind(counted, tx);
    let window = s.windows.id_of(tx.window_key());
    let held = s
        .windows
        .get(window)
        .panes
        .room_list
        .held()
        .map(str::to_owned);
    let (control, summary) = named(offer.op);
    let arrival = arrival(offer.clone(), held, &s.data);
    let (op, room) = (offer.op, offer.room.id.clone());
    let current = move |s: &App, owner: WindowId| offer.current(s, owner);
    screen_reader::perform(
        s,
        tx,
        control,
        summary.into(),
        press,
        Target::new(current, arrival),
        move |s, _| s.room_act(op, &room, posting::act(op, &room).done),
    );
}

/// Shows the commands core offers for `room`, under the pane's button.
pub fn open(s: &mut App, which: impl Which, pane: u64, room: &Room, from_pane_key: bool) {
    let items = posting::menu(room)
        .map(|item| {
            let offer = Offer {
                pane,
                place: Place::Menu,
                op: item.op,
                room: JoinOffer::of(room),
            };
            Item {
                label: item.label.into(),
                whole: None,
                // The warning belongs to the confirming button: picking Adjourn here only asks.
                destructive: false,
                disabled: false,
                pick: Box::new(move |s, tx| picked(s, tx, offer)),
            }
        })
        .collect();
    let menu = Opened::new(anchor(pane), ROOM_ACTIONS.0, items);
    *s.windows.get_mut(which).menu = Some(if from_pane_key {
        menu.return_to(crate::holder::pane_key(pane))
    } else {
        menu
    });
}

fn picked(s: &mut App, tx: &mut Tx, offer: Offer) {
    if offer.op == Op::CoreRoomAdjourn {
        let title = offer.room.title.clone();
        question(s, tx.window_key(), &title, Some(offer));
    } else {
        command(s, tx, "room menu item", offer);
    }
}

/// Opens the question before adjourning `room`, titled `title`, in the
/// window `which`, as a scene shows it. Nothing is sent here. Its Adjourn
/// holds for the room the window's Room pane shows now, if that is `room`.
pub fn ask_adjourn(s: &mut App, which: impl Which, room: &str, title: &str) {
    let offer = s
        .shown_panes(which)
        .into_iter()
        .find(|&(pane, shown)| shown == Component::Room && pane != crate::dialog::room::PANE)
        .and_then(|(pane, _)| {
            let shown = super::host_room(s, which, pane).filter(|shown| shown.id == room)?;
            Some(Offer {
                pane,
                place: Place::Menu,
                op: Op::CoreRoomAdjourn,
                room: JoinOffer::of(shown),
            })
        });
    question(s, which, title, offer);
}

/// Opens the question before adjourning the room titled `title`. Nothing
/// is sent here: the question's Adjourn sends `offer`'s command, if any.
fn question(s: &mut App, which: impl Which, title: &str, offer: Option<Offer>) {
    let question = posting::adjourn_question(title);
    s.open_dialog(
        which,
        Dialog::Confirm(Confirmation {
            title: question.title,
            detail: question.detail.into(),
            confirm: question.confirm,
            cancel: question.cancel,
            action: Box::new(move |s, tx| {
                if let Some(offer) = offer {
                    command(s, tx, "confirm adjourn", offer);
                }
            }),
        }),
    );
}
