//! The writes a shared room's status lines offer: Repair in its question,
//! and Dismiss, Delete or Edit under a write the hub refused. Opening and
//! cancelling Repair's question send nothing. Each write is one press
//! through [`screen_reader::perform`], which passes the input gate once and
//! first asks the computer to confirm a press that may not be the person's
//! own. A confirmed write goes only while the window still offers it as it
//! was pressed: in the same pane, for the same room as the pane showed it,
//! for the same refused write as its notice showed it or the same asking of
//! Repair's question, and for Edit while the room's draft is unchanged.

use alfonso_core::gate::Operation;
use alfonso_core::model::Model;
use alfonso_core::panes::room::{self as room_rules, shared as rules};
use alfonso_core::wire::rooms::{Dismissal, RepairStatus, Room, shared::PendingCreation};
use rune::{TextEdit, Tx};

use super::damaged;
use crate::panes::room_posts::{JoinOffer, focus_key, host_room, send, words_key};
use crate::source::Data;
use crate::source::screen_reader::{self, Target};
use crate::state::{App, WindowId};
use crate::views::Component;

/// The pane number the room dialog draws its room under.
const ROOM_DIALOG: u64 = crate::dialog::room::PANE;

/// Where a pane drew a refused write's notice, named by the scope its
/// controls' keys start with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// A room being created, in the room list.
    ListCreate,
    /// A room being created, picked in the Room pane.
    RoomCreate,
    /// An invitation or a leave, under the posts of the Room pane or of
    /// the room dialog.
    RoomWrite,
    /// An invitation or a leave, in Members while no Room pane shows.
    MemberWrite,
    /// The person's own post, among the posts of the Room pane or of the
    /// room dialog.
    RoomPost,
}

impl Place {
    pub(super) fn of(scope: &str) -> Option<Self> {
        Some(match scope {
            "list-create" => Self::ListCreate,
            "room-create" => Self::RoomCreate,
            "room-write" => Self::RoomWrite,
            "member-write" => Self::MemberWrite,
            "room-post" => Self::RoomPost,
            _ => return None,
        })
    }

    fn component(self) -> Component {
        match self {
            Self::ListCreate => Component::RoomList,
            Self::MemberWrite => Component::RoomMembers,
            Self::RoomCreate | Self::RoomWrite | Self::RoomPost => Component::Room,
        }
    }
}

/// What a control under a refused write's notice does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Act {
    /// Puts the notice away.
    Dismiss,
    /// Puts a refused post away.
    Delete,
    /// Puts a refused post away, then puts its words back in the room's
    /// message box.
    Edit,
}

impl Act {
    /// The name the input gate logs for the press, and the words the
    /// computer check shows. Neither names the room or the write.
    fn named(self) -> (&'static str, &'static str) {
        match self {
            Self::Dismiss => ("room-dismiss-rejection", "Dismiss the selected room notice"),
            Self::Delete => ("room-delete-rejection", "Remove the rejected room post"),
            Self::Edit => ("room-edit-rejection", "Edit the rejected room post"),
        }
    }
}

/// A refused write's notice as a pane drew it: the pane, where in it, the
/// status with its Dismiss, and for a post the post's words.
#[derive(Clone)]
pub(super) struct Drawn {
    pub(super) pane: u64,
    pub(super) place: Place,
    pub(super) status: rules::Delivery,
    pub(super) words: Option<String>,
}

/// What the notice belongs to, as the window showed it at the press.
#[derive(Clone)]
enum Owner {
    /// The room being created, as listed.
    Creation(PendingCreation),
    /// The room the pane showed.
    Room(JoinOffer),
}

/// What a press on a notice's control reviewed.
#[derive(Clone)]
struct Pressed {
    drawn: Drawn,
    act: Act,
    /// The refused write the press puts away.
    key: Dismissal,
    owner: Owner,
    /// The room the window had picked, which the Room and Members panes
    /// of a page show.
    held: Option<String>,
    /// The revision of the room's draft, which Edit adds to.
    draft: Option<u64>,
}

impl Pressed {
    fn new(s: &App, window: WindowId, drawn: Drawn, act: Act) -> Option<Self> {
        let key = drawn.status.dismiss.clone()?;
        if act == Act::Edit && drawn.words.is_none() {
            return None;
        }
        let held = s.windows.get(window).panes.room_list.held();
        let owner = match drawn.place {
            Place::ListCreate | Place::RoomCreate => {
                Owner::Creation(offered_creation(&s.data, &drawn.status)?.clone())
            }
            Place::MemberWrite => Owner::Room(JoinOffer::of(
                s.data
                    .selected_room(held)
                    .filter(|room| room.id == key.room)?,
            )),
            Place::RoomWrite | Place::RoomPost => Owner::Room(JoinOffer::of(
                shown_room(s, window, drawn.pane).filter(|room| room.id == key.room)?,
            )),
        };
        Some(Self {
            draft: s.panes.room_posts.drafts.revision(&key.room),
            held: held.map(str::to_owned),
            drawn,
            act,
            key,
            owner,
        })
    }

    /// Dismiss's operation, if the window `owner` still offers the notice
    /// as it was pressed, where it was pressed: for Edit, with the room's
    /// draft as it was too.
    fn current(&self, s: &App, owner: WindowId) -> Option<Operation> {
        let Drawn { pane, place, .. } = self.drawn;
        if !showing(s, owner, pane, place.component(), &self.key.room) {
            return None;
        }
        let held = s.windows.get(owner).panes.room_list.held();
        let room = match place {
            Place::ListCreate => None,
            Place::RoomCreate if held != Some(self.key.room.as_str()) => return None,
            Place::RoomCreate => None,
            // Members lists these writes only while no Room pane does.
            Place::MemberWrite
                if s.shown_panes(owner)
                    .iter()
                    .any(|&(_, shown)| shown == Component::Room) =>
            {
                return None;
            }
            Place::MemberWrite => s.data.selected_room(held),
            Place::RoomWrite | Place::RoomPost => shown_room(s, owner, pane),
        };
        let draft = || s.panes.room_posts.drafts.revision(&self.key.room) == self.draft;
        (self.offered(&s.data, room) && (self.act != Act::Edit || draft()))
            .then(|| rules::dismiss(&self.key))
    }

    /// Whether the notice still holds just after one change from the
    /// connection reached `data`. The room a page's pane shows comes from
    /// the window's pick as it was at the press; the window's own changes
    /// are [`Pressed::current`]'s to see.
    fn holds(&self, data: &Data) -> bool {
        let room = match self.drawn.place {
            Place::ListCreate | Place::RoomCreate => None,
            Place::MemberWrite => data.selected_room(self.held.as_deref()),
            Place::RoomWrite | Place::RoomPost => {
                arriving_room(data, self.drawn.pane, &self.key.room, self.held.as_deref())
            }
        };
        self.offered(data, room)
    }

    /// Whether `data` still shows the notice as it was drawn, for what it
    /// belonged to at the press, `room` being the room its pane shows now.
    /// Only this notice's write is looked at.
    fn offered(&self, data: &Data, room: Option<&Room>) -> bool {
        let status = &self.drawn.status;
        let offer = match &self.owner {
            Owner::Creation(creation) => {
                return offered_creation(data, status) == Some(creation);
            }
            Owner::Room(offer) => offer,
        };
        let Some(room) = room.filter(|room| offer.matches(room)) else {
            return false;
        };
        let feed = data.room_feed(&room.id);
        let local = data.room_writes.pending(&room.id);
        let dismissals = &data.room_dismissals;
        match (&self.drawn.words, self.drawn.place) {
            (Some(words), Place::RoomPost) => {
                rules::post_offered(feed, local, &self.key, dismissals, (status, words))
            }
            (None, Place::RoomWrite | Place::MemberWrite) => rules::membership_offered(
                feed,
                local,
                (&room.id, room.mode == "meeting"),
                dismissals,
                status,
            ),
            _ => false,
        }
    }
}

/// The creation the room list and a Room pane holding it show with the
/// status `status`, if one still does.
fn offered_creation<'a>(data: &'a Data, status: &rules::Delivery) -> Option<&'a PendingCreation> {
    rules::offered_creation(
        &data.room_pending_creates,
        &data.rooms,
        data.room_list_hub.is_some(),
        &data.room_dismissals,
        status,
    )
}

/// Whether the window `owner` still shows the pane `pane` as `component`
/// with nothing over it: for the room dialog, the dialog open on `room`;
/// for a page's pane, no dialog or menu.
fn showing(s: &App, owner: WindowId, pane: u64, component: Component, room: &str) -> bool {
    let window = s.windows.get(owner);
    if window.menu.is_some() {
        return false;
    }
    if pane == ROOM_DIALOG {
        return component == Component::Room
            && crate::dialog::room::opened(s, owner).is_some_and(|open| open.request.room == room);
    }
    window.dialog.is_none() && s.shown_panes(owner).contains(&(pane, component))
}

/// The room the Room pane `pane`, or the room dialog, shows in the window
/// `owner`, by the rules it draws by.
fn shown_room(s: &App, owner: WindowId, pane: u64) -> Option<&Room> {
    let room = host_room(s, owner, pane);
    (pane == ROOM_DIALOG || room_rules::before_room(&s.data.rooms, room.is_some()).is_none())
        .then_some(room)
        .flatten()
}

/// The room the Room pane `pane` comes to show after a change from the
/// connection: the room dialog's own room `room`, or the room the window's
/// pick `held` comes to.
fn arriving_room<'a>(
    data: &'a Data,
    pane: u64,
    room: &str,
    held: Option<&str>,
) -> Option<&'a Room> {
    if pane == ROOM_DIALOG {
        return data.rooms.rows.get(room);
    }
    let picked = data.selected_room(held);
    room_rules::before_room(&data.rooms, picked.is_some())
        .is_none()
        .then_some(picked)
        .flatten()
}

/// The press on `act`'s control under the notice `drawn`, counted in the
/// run of clicks on the control `counted`. The person's own pointer or
/// keyboard puts the write away at once; any other press first asks the
/// computer check, and it goes once that is confirmed, if the window still
/// offers the notice as it was pressed. Edit then puts the post's words
/// back, after what the room's message box holds, only once the write was
/// put away.
pub(super) fn refused(s: &mut App, tx: &mut Tx, counted: &str, drawn: Drawn, act: Act) {
    let press = s.press_kind(counted, tx);
    let window = s.windows.id_of(tx.window_key());
    let Some(pressed) = Pressed::new(s, window, drawn, act) else {
        return;
    };
    let (control, summary) = act.named();
    let (key, pane, words) = (
        pressed.key.clone(),
        pressed.drawn.pane,
        pressed.drawn.words.clone(),
    );
    let arrival = {
        let pressed = pressed.clone();
        move |data: &Data, _: &Model| pressed.holds(data)
    };
    let current = move |s: &App, owner: WindowId| pressed.current(s, owner);
    screen_reader::perform(
        s,
        tx,
        control,
        summary.into(),
        press,
        Target::new(current, arrival),
        move |s, tx| {
            if s.dismiss_room_write(&key)
                && act == Act::Edit
                && let Some(words) = words
            {
                put_back(s, tx, pane, &key.room, &words);
            }
        },
    );
}

/// Puts a refused post's `words` back in `room`'s message box in the
/// window `tx` runs in, after what the box holds, keeps the draft, and
/// puts the keyboard there.
fn put_back(s: &mut App, tx: &mut Tx, pane: u64, room: &str, words: &str) {
    send::restore_draft(s, room);
    let which = tx.window_key();
    let field = &mut send::editor(s, which, room).after;
    let text = rules::edit_text(&field.text, words);
    *field = TextEdit::new("");
    field.insert(&text);
    send::keep_draft(s, which, room);
    crate::ui::focus(tx, words_key(pane, room));
}

/// Repair's question as a press on its Repair reviewed it: the pane, the
/// room as the pane showed it, the window's pick, and which asking of the
/// question was open.
#[derive(Clone)]
struct Mending {
    pane: u64,
    room: JoinOffer,
    held: Option<String>,
    asked: u64,
}

impl Mending {
    /// Repair's operation, if the window `owner` still shows the question,
    /// as the same asking, for the room as it was pressed, and the room
    /// still needs a repair.
    fn current(&self, s: &App, owner: WindowId) -> Option<Operation> {
        let question = &s.panes.room_posts.repair;
        let id = &self.room.id;
        if !showing(s, owner, self.pane, Component::Room, id)
            || question.asking(id) != Some(self.asked)
            || !shown_room(s, owner, self.pane).is_some_and(|room| self.holds_for(&s.data, room))
        {
            return None;
        }
        question.operation(id)
    }

    /// Whether the room still needs a repair as it was pressed for, just
    /// after one change from the connection reached `data`.
    fn holds(&self, data: &Data) -> bool {
        arriving_room(data, self.pane, &self.room.id, self.held.as_deref())
            .is_some_and(|room| self.holds_for(data, room))
    }

    /// Whether `room` is the room pressed for, as the pane showed it, and
    /// its copy is still damaged with no repair of it under way: when the
    /// question offers Repair.
    fn holds_for(&self, data: &Data, room: &Room) -> bool {
        self.room.matches(room)
            && damaged(data, room)
            && !data
                .room_writes
                .repair_status(&room.id)
                .is_some_and(|status| *status == RepairStatus::Sending || status.rebuilding())
    }
}

/// The press on Repair in its question for `room`, open as the asking
/// `asked`, counted in the run of clicks on the control `counted`. The
/// person's own pointer or keyboard repairs at once; any other press first
/// asks the computer check, and the repair goes once that is confirmed, if
/// the window still shows the same question. The question stays open until
/// the repair goes.
pub(super) fn repair(s: &mut App, tx: &mut Tx, counted: &str, pane: u64, room: &str, asked: u64) {
    let press = s.press_kind(counted, tx);
    let window = s.windows.id_of(tx.window_key());
    let Some(shown) = shown_room(s, window, pane).filter(|shown| shown.id == room) else {
        return;
    };
    let mending = Mending {
        pane,
        room: JoinOffer::of(shown),
        held: s
            .windows
            .get(window)
            .panes
            .room_list
            .held()
            .map(str::to_owned),
        asked,
    };
    let room = room.to_owned();
    let arrival = {
        let mending = mending.clone();
        move |data: &Data, _: &Model| mending.holds(data)
    };
    let current = move |s: &App, owner: WindowId| mending.current(s, owner);
    screen_reader::perform(
        s,
        tx,
        "room-repair",
        "Repair the selected room".into(),
        press,
        Target::new(current, arrival),
        move |s, tx| {
            s.panes.room_posts.repair.cancel();
            s.repair_room(&room);
            crate::ui::focus(tx, focus_key(pane));
        },
    );
}
