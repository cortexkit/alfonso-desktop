//! The controls Tab stops at in Rooms, a Room pane and Members before it
//! goes on to the next pane: Repair and its question, and the Edit, Delete
//! or Dismiss under a post or an invitation that didn't go through, in the
//! order each pane draws them. The status bar names Tab for these controls
//! only while there are any.

use alfonso_core::panes::room::{self as room_rules, posting, shared as rules};
use alfonso_core::wire::rooms::{PendingSend, Room, shared::WriteState};
use rune::Tx;

use super::{RepairStatus, damaged};
use crate::panes::room_posts::{viewport, waiting};
use crate::state::{App, InWindow};
use crate::views::Component;

/// The control that puts a refused write away, in the notice drawn under
/// `scope`.
pub(in crate::panes::room_posts) fn remove_key(scope: &str, pane: u64, send_id: &str) -> String {
    format!("{scope}-remove-{pane}-{send_id}")
}

/// The control that puts a refused post's words back in the message box.
pub(in crate::panes::room_posts) fn edit_key(scope: &str, pane: u64, send_id: &str) -> String {
    format!("{scope}-edit-{pane}-{send_id}")
}

/// Repair, which opens its question.
pub(in crate::panes::room_posts) fn ask_repair_key(pane: u64) -> String {
    format!("room-ask-repair-{pane}")
}

/// Repair in its question.
pub(in crate::panes::room_posts) fn confirm_repair_key(pane: u64) -> String {
    format!("room-confirm-repair-{pane}")
}

/// Cancel in Repair's question.
pub(in crate::panes::room_posts) fn cancel_repair_key(pane: u64) -> String {
    format!("room-cancel-repair-{pane}")
}

/// Try again under a request that may not have arrived.
pub(in crate::panes::room_posts) fn retry_key(id: &str) -> String {
    format!("room-retry-{id}")
}

/// Discard under a request that may not have arrived.
pub(in crate::panes::room_posts) fn discard_key(id: &str) -> String {
    format!("room-discard-{id}")
}

/// One control Tab stops at.
struct Stop {
    key: String,
    /// The scrolling list of posts and the row in it that holds the
    /// control. The list builds only the rows near sight, so it must come to
    /// the row before the control can take the keyboard.
    row: Option<(String, String)>,
}

impl Stop {
    fn new(key: String) -> Self {
        Self { key, row: None }
    }
}

/// Whether Tab stops at a control of the pane `pane`, shown as `component`.
pub(crate) fn any(s: &InWindow, component: Component, pane: u64) -> bool {
    !of(s, component, pane).is_empty()
}

/// Tab in `pane`, backwards when `back`: moves through its controls. False
/// past either end and when there are none, so Tab goes on to the next pane.
pub(crate) fn tab_key(s: &App, component: Component, pane: u64, back: bool, tx: &mut Tx) -> bool {
    let mut stops = of(&InWindow::new(s, tx.window_key()), component, pane);
    let at = stops
        .iter()
        .position(|stop| tx.focused() == Some(stop.key.as_str()));
    let next = match at {
        Some(at) if back => at.checked_sub(1),
        Some(at) => Some(at + 1),
        None => (!back).then_some(0),
    };
    let Some(next) = next.filter(|next| *next < stops.len()) else {
        return false;
    };
    let Stop { key, row } = stops.swap_remove(next);
    match row {
        Some((list, row)) => tx.scroll_into_view_in(list, row),
        None => tx.scroll_into_view(key.clone()),
    }
    crate::ui::focus_when_shown(tx, key);
    true
}

fn of(s: &InWindow, component: Component, pane: u64) -> Vec<Stop> {
    match component {
        Component::RoomList => crate::panes::room_list::dismissals(s, pane)
            .into_iter()
            .map(|id| Stop::new(remove_key("list-create", pane, &id)))
            .collect(),
        Component::Room => in_room(s, pane),
        Component::RoomMembers => crate::panes::room_members::dismissals(s, pane)
            .into_iter()
            .map(|id| Stop::new(remove_key("member-write", pane, &id)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Room pane `pane`'s, from its top: Repair, the posts, then what stands
/// between the posts and the message box.
fn in_room(s: &InWindow, pane: u64) -> Vec<Stop> {
    let held = s.window().panes.room_list.held();
    if let Some(creation) = held.and_then(|id| s.data.room_pending_creates.entry(&s.data.rooms, id))
    {
        let unlisted =
            s.data.room_pending_creates.unlisted(creation) && s.data.room_list_hub.is_some();
        return matches!(creation.state, WriteState::Rejected(_))
            .then(|| rules::creation_delivery(creation, unlisted, &s.data.room_dismissals))
            .flatten()
            .and_then(|status| status.dismiss)
            .map(|key| Stop::new(remove_key("room-create", pane, &key.send_id)))
            .into_iter()
            .collect();
    }
    let Some(room) = s
        .data
        .selected_room(held)
        .filter(|_| room_rules::before_room(&s.data.rooms, true).is_none())
    else {
        return Vec::new();
    };
    let mut stops = repair(s, pane, room);
    let feed = s.data.room_feed(&room.id);
    let local = s.data.room_writes.pending(&room.id);
    let dismissals = &s.data.room_dismissals;
    if matches!(feed.read, Some(Ok(_))) {
        for id in rules::posts_on_their_way(feed, local, &room.id, dismissals) {
            let keys = match rules::shared_post(feed, local, &id, dismissals) {
                Some((status, _)) => refused_post(pane, &status),
                None => local
                    .iter()
                    .find(|pending| pending.id == id)
                    .map_or_else(Vec::new, unsent),
            };
            let row = (viewport(pane, &room.id), posting::sending_key(&id));
            stops.extend(keys.into_iter().map(|key| Stop {
                key,
                row: Some(row.clone()),
            }));
        }
    }
    stops.extend(
        posting::kept_above(feed, local, &room.id)
            .flat_map(unsent)
            .map(Stop::new),
    );
    stops.extend(
        rules::membership_deliveries(feed, local, &room.id, room.mode == "meeting", dismissals)
            .into_iter()
            .filter_map(|status| status.dismiss)
            .map(|key| Stop::new(remove_key("room-write", pane, &key.send_id))),
    );
    stops
}

/// Repair, or Repair and Cancel while its question is open.
fn repair(s: &InWindow, pane: u64, room: &Room) -> Vec<Stop> {
    let under_way = s
        .data
        .room_writes
        .repair_status(&room.id)
        .is_some_and(|status| *status == RepairStatus::Sending || status.rebuilding());
    if !damaged(&s.data, room) || under_way {
        return Vec::new();
    }
    if s.panes.room_posts.repair.asking(&room.id).is_some() {
        vec![
            Stop::new(confirm_repair_key(pane)),
            Stop::new(cancel_repair_key(pane)),
        ]
    } else {
        vec![Stop::new(ask_repair_key(pane))]
    }
}

/// Edit and Delete under a post the hub refused.
fn refused_post(pane: u64, status: &rules::Delivery) -> Vec<String> {
    let Some(key) = &status.dismiss else {
        return Vec::new();
    };
    let remove = remove_key("room-post", pane, &key.send_id);
    if status.reason.is_some() {
        vec![edit_key("room-post", pane, &key.send_id), remove]
    } else {
        vec![remove]
    }
}

/// What this app's own request offers that didn't go straight through: the
/// mark of a post, which opens its menu or tries it now, or Try again and
/// Discard.
fn unsent(pending: &PendingSend) -> Vec<String> {
    if posting::post_mark(pending).is_some() {
        vec![waiting::mark_key(&pending.id)]
    } else if posting::sending_status(&pending.state).retry {
        vec![retry_key(&pending.id), discard_key(&pending.id)]
    } else {
        Vec::new()
    }
}
