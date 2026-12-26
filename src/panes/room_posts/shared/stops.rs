//! The controls Tab stops at in Rooms, a Room pane and Members before it
//! goes on to the next pane: New room, Repair and its question, and the Edit,
//! Delete or Dismiss under a post or an invitation that didn't go through, in
//! the order each pane draws them. `crate::panes::stops` moves the keyboard
//! through them.

use alfonso_core::panes::room::{self as room_rules, posting, shared as rules};
use alfonso_core::wire::rooms::{PendingSend, Room, shared::WriteState};

use super::{RepairStatus, damaged};
use crate::panes::room_posts::{viewport, waiting};
use crate::panes::stops::Stop;
use crate::state::InWindow;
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

/// New room at the end of the Rooms list's header, while it is drawn. The
/// status bar names it by its own key.
fn new_room(s: &InWindow, pane: u64) -> Option<Stop> {
    let key = crate::panes::room_list::new_room_stop(s, pane)?;
    Some(Stop::new(key).with_own_key())
}

/// The controls of pane `pane`, shown as `component`, one of the three.
pub(in crate::panes) fn of(s: &InWindow, component: Component, pane: u64) -> Vec<Stop> {
    match component {
        Component::RoomList => new_room(s, pane)
            .into_iter()
            .chain(
                crate::panes::room_list::dismissals(s, pane)
                    .into_iter()
                    .map(|id| Stop::new(remove_key("list-create", pane, &id))),
            )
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
            let (list, row) = (viewport(pane, &room.id), posting::sending_key(&id));
            stops.extend(
                keys.into_iter()
                    .map(|key| Stop::in_list(key, list.clone(), row.clone())),
            );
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
