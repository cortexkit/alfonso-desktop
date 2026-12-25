//! The device confirms one revision of a room post. Undo, an edit in
//! another window or a change to Urgent can leave the same words on
//! screen without leaving the same post to send.

use std::rc::Rc;

use alfonso_core::gate::Operation;
use alfonso_core::model::Model;
use alfonso_core::panes::room::{self as rules, posting};
use rune::Tx;

use crate::panes::room_posts::{JoinOffer, shared};
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, WindowId};
use crate::views::Component;

pub(super) struct Post {
    pub room: JoinOffer,
    pub pane: u64,
    pub text: String,
    pub sent: u64,
    pub switch: bool,
    pub revision: u64,
    pub urgent: bool,
}

impl Post {
    fn offered(&self, data: &Data, model: &Model, held: Option<&str>) -> bool {
        let room = if self.pane == crate::dialog::room::PANE {
            data.rooms.rows.get(&self.room.id)
        } else {
            if held.is_some_and(|id| data.room_pending_creates.entry(&data.rooms, id).is_some()) {
                return false;
            }
            let picked = data.selected_room(held);
            if rules::before_room(&data.rooms, picked.is_some()).is_some() {
                return false;
            }
            picked
        };
        let Some(room) = room.filter(|room| self.room.matches(room)) else {
            return false;
        };
        if !room.can_post || shared::blocked_in(data, room) {
            return false;
        }
        if !self.switch {
            return !self.urgent;
        }
        let names = data
            .room_feed(&room.id)
            .read
            .as_ref()
            .and_then(|read| read.as_ref().ok())
            .map(|read| {
                posting::handles(read, &|id| model.agent(id).map(|agent| agent.name.clone()))
            })
            .unwrap_or_default();
        posting::goes_urgent(self.switch, room, &self.text, &names) == self.urgent
    }

    fn current(&self, s: &App, owner: WindowId) -> Option<Operation> {
        let window = s.windows.get(owner);
        if self.pane == crate::dialog::room::PANE {
            let opened = crate::dialog::room::opened(s, owner)?;
            if opened.request.room != self.room.id {
                return None;
            }
        } else if window.dialog.is_some()
            || !s.shown_panes(owner).contains(&(self.pane, Component::Room))
        {
            return None;
        }
        let shared = s.panes.room_posts.drafts.by_room.get(&self.room.id)?;
        let views = window.panes.room_posts.views.borrow();
        let view = views.get(&self.pane)?;
        (view.room == self.room.id
            && view.urgent == self.switch
            && view.urgency_revision == self.revision
            && shared.revision() == self.sent
            && window.boxes.room(&self.room.id)?.showed(shared)
            && self.offered(&s.data, &s.model, window.panes.room_list.held()))
        .then(|| posting::post(&self.room.id, &self.text))
    }
}

pub(super) fn submit(s: &mut App, control: &str, post: Post, tx: &mut Tx) {
    let press = s.press_kind(control, tx);
    let held = s
        .windows
        .get(tx.window_key())
        .panes
        .room_list
        .held()
        .map(str::to_owned);
    let summary = if post.urgent {
        "Post the urgent message to the selected room"
    } else {
        "Post the message to the selected room"
    };
    let post = Rc::new(post);
    let current = post.clone();
    let arrival = post.clone();
    screen_reader::perform(
        s,
        tx,
        "room-post",
        summary.into(),
        press,
        Target::new(
            move |s, owner| current.current(s, owner),
            move |data, model| arrival.offered(data, model, held.as_deref()),
        ),
        move |s, tx| super::post(s, &post, tx),
    );
}
