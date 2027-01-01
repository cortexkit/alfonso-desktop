//! Shared presentation and navigation for the Rooms list and Members pane.

use crate::clock::Zone;
use std::collections::HashMap;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::gate::Operation;
use crate::model::{Agent, Model, last_activity};
use crate::panes::empty::Empty;
use crate::wire::fleet::Fleet;
use crate::wire::rooms::{Member, Room, RoomFeed, Rooms};

pub mod creation;

/// The title of the pane listing the rooms the person can see.
pub const ROOMS_TITLE: &str = "Rooms";
/// The title of the pane showing who belongs to the room picked.
pub const MEMBERS_TITLE: &str = "Members";
/// The label of the Rooms list's button that opens the new room dialog.
pub const NEW_ROOM: &str = "New room";
/// The tooltip for that button, including its key.
pub const NEW_ROOM_HINT: &str = "New room (n)";
/// The command list's row that opens the new room dialog.
pub const NEW_ROOM_COMMAND: &str = "New room…";
/// Words shared by the search field and its keyboard shortcut.
pub const SEARCH_ROOMS: &str = "Search rooms";
/// The screen-reader label for the button that opens the invitation dialog.
pub const INVITE_LABEL: &str = "Add a Fonso to this room";
/// The visible words for that button.
pub const INVITE_TEXT: &str = "+ Add a Fonso";
/// The words on the button that confirms an invitation.
pub const CONFIRM_INVITE: &str = "Add";
/// The words on the button that drops a proposed invitation.
pub const CANCEL_INVITE: &str = "Cancel";
/// The saved record of the last activity this computer showed in each room.
pub const SEEN_FILE: &str = "rooms-seen.json";

const READING: &str = "Reading…";
const STRIP_BELOW: f32 = 84.;
const PERSON: &str = "ck-operator";

fn ended(room: &Room) -> bool {
    matches!(room.state.as_str(), "adjourned" | "cancelled" | "canceled")
}

fn room_order(a: &Room, b: &Room) -> std::cmp::Ordering {
    // The room list is stored in a map with no stable iteration order.
    b.updated_at
        .cmp(&a.updated_at)
        .then(a.title.cmp(&b.title))
        .then(a.id.cmp(&b.id))
}

fn sections(rooms: &Rooms) -> [(&'static str, Vec<&Room>); 3] {
    let mut list: Vec<_> = rooms.rows.values().collect();
    list.sort_by(|a, b| room_order(a, b));
    let (over, live): (Vec<_>, Vec<_>) = list.into_iter().partition(|room| ended(room));
    let (meetings, channels): (Vec<_>, Vec<_>) =
        live.into_iter().partition(|room| room.mode == "meeting");
    [
        ("Channels", channels),
        ("Meetings", meetings),
        ("Ended", over),
    ]
}

fn search_text(text: &str) -> String {
    text.trim()
        .trim_start_matches('#')
        .nfd()
        .filter(|ch| !is_combining_mark(*ch))
        .collect()
}

/// Whitespace and a leading channel sign don't narrow the list.
pub fn searching(query: &str) -> bool {
    !search_text(query).trim().is_empty()
}

fn matched_sections<'a>(rooms: &'a Rooms, query: &str) -> [(&'static str, Vec<&'a Room>); 3] {
    let query = search_text(query);
    let mut groups = sections(rooms);
    if query.trim().is_empty() {
        return groups;
    }
    for (_, rooms) in &mut groups {
        let names: Vec<_> = rooms.iter().map(|room| search_text(&room.title)).collect();
        let mut hits = vec![true; names.len()];
        for word in query.split_whitespace() {
            let mut matching = vec![false; names.len()];
            for index in crate::picker::matches(&names, word) {
                matching[index] = true;
            }
            for (hit, matched) in hits.iter_mut().zip(matching) {
                *hit &= matched;
            }
        }
        // The picker ranks matches, but rooms keep their order by activity.
        let mut hits = hits.into_iter();
        rooms.retain(|_| hits.next().unwrap_or(false));
    }
    groups
}

/// The sequence of the newest event this computer showed in each room.
/// It marks unseen activity only where Prefrontal gives no unread count.
#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub struct SeenRooms(HashMap<String, u64>);

impl SeenRooms {
    /// Marks first encounters as seen so only later activity counts as new.
    /// Returns whether the record changed and needs to be saved.
    pub fn meet(&mut self, rooms: &Rooms) -> bool {
        let mut changed = false;
        for room in rooms.rows.values() {
            if !self.0.contains_key(&room.id) {
                self.0.insert(room.id.clone(), room.head_seq);
                changed = true;
            }
        }
        changed
    }

    /// Marks the room seen through its newest event, returning whether the record changed.
    pub fn open(&mut self, room: &Room) -> bool {
        if self.0.get(&room.id) == Some(&room.head_seq) {
            return false;
        }
        self.0.insert(room.id.clone(), room.head_seq);
        true
    }

    /// Whether the room has activity since this computer last showed it.
    pub fn is_new(&self, room: &Room) -> bool {
        self.0
            .get(&room.id)
            .is_some_and(|&seen| room.head_seq > seen)
    }
}

/// The rooms in card order, including ended rooms only when their section is open.
pub fn ordered(rooms: &Rooms, show_ended: bool) -> Vec<&Room> {
    ordered_matches(rooms, show_ended, "")
}

/// The cards that the query leaves visible, in the same order as the list.
pub fn ordered_matches<'a>(rooms: &'a Rooms, show_ended: bool, query: &str) -> Vec<&'a Room> {
    let [(_, mut channels), (_, meetings), (_, over)] = matched_sections(rooms, query);
    channels.extend(meetings);
    if show_ended || searching(query) {
        channels.extend(over);
    }
    channels
}

/// The picked room, or the first room in list order if the person hasn't picked one.
/// An explicit pick of a room that is no longer listed does not fall back.
pub fn picked<'a>(rooms: &'a Rooms, held: Option<&str>) -> Option<&'a Room> {
    match held {
        Some(id) => rooms.rows.get(id),
        None => ordered(rooms, true).into_iter().next(),
    }
}

/// The room reached by a keyboard step through the visible sections.
pub fn step_room<'a>(
    rooms: &'a Rooms,
    show_ended: bool,
    held: Option<&str>,
    by: isize,
) -> Option<&'a Room> {
    let list = ordered(rooms, show_ended);
    let current = picked(rooms, held).and_then(|room| list.iter().position(|r| r.id == room.id));
    step_index(list.len(), current, by).map(|at| list[at])
}

/// A keyboard step from a result, without changing the open room. No cursor
/// means Down starts at the top and Up starts at the bottom.
pub fn step_match<'a>(
    rooms: &'a Rooms,
    show_ended: bool,
    query: &str,
    cursor: Option<&str>,
    by: isize,
) -> Option<&'a Room> {
    let list = ordered_matches(rooms, show_ended, query);
    let current = cursor.and_then(|id| list.iter().position(|room| room.id == id));
    step_index(list.len(), current, by).map(|at| list[at])
}

fn step_index(count: usize, current: Option<usize>, by: isize) -> Option<usize> {
    let last = count.checked_sub(1)? as isize;
    Some(match (by, current) {
        (isize::MIN, _) => 0,
        (isize::MAX, _) => last,
        (by, Some(at)) => (at as isize).saturating_add(by).clamp(0, last),
        (by, None) if by > 0 => 0,
        (_, None) => last,
    } as usize)
}

/// The Rooms list's letter shortcuts, in addition to the shared navigation keys.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ListKey {
    /// Open the dialog for a new room.
    New,
    /// Open or fold the ended rooms section.
    ToggleEnded,
    /// Move the keyboard to the search field, if shown.
    Search,
}

/// Resolves the Rooms list's letter shortcuts.
pub fn list_key(key: &str) -> Option<ListKey> {
    match key {
        "n" => Some(ListKey::New),
        "e" => Some(ListKey::ToggleEnded),
        "/" => Some(ListKey::Search),
        _ => None,
    }
}

fn unread(room: &Room, seen: &SeenRooms) -> bool {
    room.unread
        .map_or_else(|| seen.is_new(room), |count| count > 0)
}

fn named(room: &Room) -> bool {
    room.mentions.is_some_and(|n| n > 0)
}

/// The number of live rooms with new activity and the number with posts naming
/// the person, respectively. The rail uses these for its Rooms indicator.
pub fn rooms_unread(rooms: &Rooms, seen: &SeenRooms) -> (usize, usize) {
    rooms
        .rows
        .values()
        .filter(|room| !ended(room))
        .fold((0, 0), |(new, mentions), room| {
            (
                new + usize::from(unread(room, seen)),
                mentions + usize::from(named(room)),
            )
        })
}

/// The list body at its measured size.
pub enum List {
    /// A first read has not answered; either the reading words or the failure's sentence.
    Notice(String),
    /// A short strip showing the number of live rooms and rooms with new activity.
    Strip(String),
    /// A search that found no rooms by that name.
    NoMatch(String),
    /// The full card list, or the empty sentence after a successful read.
    Cards {
        /// Only nonempty sections, in the order the person sees them.
        sections: Vec<Section>,
        /// The words for a read that found no rooms.
        empty: Option<Empty>,
    },
}

/// One group of rooms, including its heading even when ended cards are folded away.
pub struct Section {
    pub caption: String,
    pub cards: Vec<Card>,
    /// The accessible switch in the ended section's heading, absent elsewhere.
    pub toggle: Option<EndedSwitch>,
}

/// What the ended section's switch shows and says in its current state.
#[derive(Hash)]
pub struct EndedSwitch {
    /// The ended rooms are listed under the heading now.
    pub expanded: bool,
    /// What a screen reader says for the switch.
    pub label: &'static str,
}

/// What a room card draws and which room a press picks.
#[derive(Clone, Hash)]
pub struct Card {
    /// The room's id, which is also the stable basis of its badge colour.
    pub id: String,
    /// The title is also the screen-reader label of the card button.
    pub title: String,
    /// The line under the title: the kind of room where there is room for
    /// it, and how long ago something last happened in it.
    pub detail: String,
    /// True for the meeting badge rather than the channel badge.
    pub meeting: bool,
    /// Whether the card shows a room that has ended.
    pub ended: bool,
    pub selected: bool,
    pub unread: Option<UnreadMark>,
}

/// The mark drawn alongside a room's detail line when it has unseen activity.
#[derive(Clone, Hash)]
pub enum UnreadMark {
    /// The desktop knows that something changed, but has no count to show.
    Dot,
    /// Prefrontal's unread count, highlighted if a post names the person.
    Count { text: String, named: bool },
}

/// The stable hue of a room's badge, as a fraction of the colour wheel.
pub fn hue(id: &str) -> f32 {
    // FNV-1a over the id's bytes, the hash the Alfonso phone app uses, so
    // a room has the same badge colour on every device and on every run.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in id.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    (hash % 360) as f32 / 360.
}

/// What the list says after a read that found no rooms.
fn no_rooms() -> Empty {
    Empty::new(
        "No rooms yet",
        "Rooms you and your Fonsos share show here.",
        super::room::NO_ROOMS,
    )
}

/// Decides which Rooms list to draw and the words and cards it holds.
pub fn list(
    rooms: &Rooms,
    seen: &SeenRooms,
    held: Option<&str>,
    show_ended: bool,
    [w, h]: [f32; 2],
    now: i64,
    zone: Zone,
) -> List {
    list_matching(rooms, seen, held, (show_ended, ""), [w, h], now, zone)
}

/// Decides what the room list shows with a search in progress.
pub fn list_matching(
    rooms: &Rooms,
    seen: &SeenRooms,
    held: Option<&str>,
    (show_ended, query): (bool, &str),
    [w, h]: [f32; 2],
    now: i64,
    zone: Zone,
) -> List {
    if !rooms.read {
        return List::Notice(rooms.failed.as_deref().unwrap_or(READING).to_owned());
    }
    if h < STRIP_BELOW {
        let sections = sections(rooms);
        let live = sections[0].1.len() + sections[1].1.len();
        let fresh = sections
            .iter()
            .flat_map(|(_, rooms)| rooms)
            .filter(|r| unread(r, seen))
            .count();
        let mut summary = format!("{live} live");
        if fresh > 0 {
            summary.push_str(&format!(" · {fresh} with new activity"));
        }
        return List::Strip(summary);
    }
    let searching = searching(query);
    let selected = picked(rooms, held).map(|room| room.id.as_str());
    let sections: Vec<_> = matched_sections(rooms, query)
        .into_iter()
        .enumerate()
        .filter_map(|(i, (title, rooms))| {
            if rooms.is_empty() {
                return None;
            }
            let toggle = (i == 2 && !searching).then_some(EndedSwitch {
                expanded: show_ended,
                label: if show_ended {
                    "Hide ended rooms"
                } else {
                    "Show ended rooms"
                },
            });
            Some(Section {
                caption: format!("{title} · {}", rooms.len()),
                cards: if toggle.is_none() || show_ended {
                    rooms
                        .into_iter()
                        .map(|room| card(room, seen, selected, w >= 240., now, zone))
                        .collect()
                } else {
                    Vec::new()
                },
                toggle,
            })
        })
        .collect();
    if searching && sections.is_empty() {
        return List::NoMatch(format!("No rooms match “{}”.", query.trim()));
    }
    List::Cards {
        empty: sections.is_empty().then(no_rooms),
        sections,
    }
}

fn card(
    room: &Room,
    seen: &SeenRooms,
    selected: Option<&str>,
    kind: bool,
    now: i64,
    zone: Zone,
) -> Card {
    let meeting = room.mode == "meeting";
    let mut detail = Vec::new();
    if kind {
        detail.push(if meeting { "Meeting" } else { "Channel" }.into());
    }
    if room.state != "active" {
        detail.push(if room.state == "canceled" {
            "cancelled".into()
        } else {
            room.state.clone()
        });
    }
    if let Some(at) = room.updated_at {
        detail.push(last_activity(now, at, zone));
    }
    let unread = match room.unread {
        None if seen.is_new(room) => Some(UnreadMark::Dot),
        Some(count) if count > 0 => Some(UnreadMark::Count {
            text: if named(room) {
                format!("@ {count}")
            } else {
                count.to_string()
            },
            named: named(room),
        }),
        _ => None,
    };
    Card {
        id: room.id.clone(),
        title: room.title.clone(),
        detail: if room.hub_fault.is_some() {
            super::room::shared::NOT_SYNCING.into()
        } else {
            detail.join(" · ")
        },
        meeting,
        ended: ended(room),
        selected: selected == Some(&room.id),
        unread,
    }
}

/// The members of the room that was read: chair first, then those currently
/// in the room, then by the names they are shown by. Members with the same name keep their order
/// even when a new read lists their identities in a different order.
pub fn member_order(feed: Option<&RoomFeed>) -> Vec<Member> {
    let Some(Ok(read)) = feed.and_then(|f| f.read.as_ref()) else {
        return Vec::new();
    };
    let mut members = read.members.clone();
    members.sort_by(listed_before);
    members
}

/// What a member is called in the list. A room stores a name for the person,
/// too, which they don't see there.
fn shown_name(member: &Member) -> &str {
    if member.identity.harness == PERSON {
        "You"
    } else {
        &member.name
    }
}

/// The order of [`member_order`].
fn listed_before(a: &Member, b: &Member) -> std::cmp::Ordering {
    (a.role != "chair")
        .cmp(&(b.role != "chair"))
        .then(b.entered.cmp(&a.entered))
        .then(shown_name(a).cmp(shown_name(b)))
        .then(a.identity.harness.cmp(&b.identity.harness))
        .then(a.identity.session.cmp(&b.identity.session))
}

/// The row `member` has in the order of [`member_order`], if the room
/// `feed` shows still lists them. Found by comparing each member in place,
/// without copying or sorting the members, so a check can look again after
/// every change.
pub fn row_of(feed: &RoomFeed, member: &Member) -> Option<usize> {
    let Some(Ok(read)) = &feed.read else {
        return None;
    };
    let at = read
        .members
        .iter()
        .position(|listed| same_member(listed, member))?;
    let listed = &read.members[at];
    // The sort is stable, so of members that tie, the one listed first
    // comes first.
    Some(
        read.members
            .iter()
            .enumerate()
            .filter(|&(other, before)| match listed_before(before, listed) {
                std::cmp::Ordering::Less => true,
                std::cmp::Ordering::Equal => other < at,
                std::cmp::Ordering::Greater => false,
            })
            .count(),
    )
}

/// Whether `a` and `b` are the same member: the same Alfonso, name, role
/// and identity in the room. Whether they are in the room right now is
/// left out, as it does not change who a removal removes.
pub fn same_member(a: &Member, b: &Member) -> bool {
    a.agent == b.agent && a.name == b.name && a.role == b.role && a.identity == b.identity
}

/// Whether the room `feed` shows still lists `member` and lets the person
/// remove them.
pub fn lists_removable(feed: &RoomFeed, member: &Member) -> bool {
    let Some(Ok(read)) = &feed.read else {
        return false;
    };
    read.members
        .iter()
        .any(|listed| same_member(listed, member) && removable(listed))
}

/// A row in the list of Alfonsos the person can add to the room.
pub struct Invitee<'a> {
    /// The Alfonso to propose, also shown by their creature and status.
    pub agent: &'a Agent,
    /// What picking the row proposes, in words for the person.
    pub label: String,
}

/// The Alfonsos not already seated, in fleet order. Without a room there is no picker.
pub fn invitees<'a>(feed: &RoomFeed, model: &'a Model) -> Option<Vec<Invitee<'a>>> {
    feed.room.as_ref()?;
    let in_room: Vec<String> = member_order(Some(feed))
        .into_iter()
        .filter_map(|member| member.agent)
        .collect();
    Some(
        model
            .agents
            .iter()
            .filter(|agent| !in_room.contains(&agent.id))
            .map(|agent| Invitee {
                label: format!("Add {}", agent.name),
                agent,
            })
            .collect(),
    )
}

/// Proposes adding the Alfonso named `name`, clearing the previous outcome.
pub fn propose_invitee(feed: &mut RoomFeed, name: &str) {
    feed.inviting = Some(name.to_string());
    feed.proposal = feed.proposal.wrapping_add(1);
    feed.membership = None;
}

/// Drops the proposed Alfonso without sending anything.
pub fn cancel_invite(feed: &mut RoomFeed) {
    feed.inviting = None;
    feed.proposal = feed.proposal.wrapping_add(1);
}

/// The room and the registry name its Add button would send, when proposed.
pub fn proposed_invite(feed: &RoomFeed) -> Option<(&str, &str)> {
    Some((feed.room.as_deref()?, feed.inviting.as_deref()?))
}

/// What the Add button invites, as the person saw it proposed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Invitation {
    pub room: String,
    /// The registry name the invitation addresses.
    pub name: String,
    /// The one Alfonso of that name the room could take.
    pub agent: String,
    /// Which proposal it is ([`RoomFeed::proposal`]).
    pub proposal: u64,
}

/// The invitation the Add button stands for now: an Alfonso proposed in a
/// room that still lets the person bring one in, whose name belongs to
/// exactly one Alfonso not already seated there. None otherwise, so Add
/// does nothing.
pub fn invitation(feed: &RoomFeed, model: &Model) -> Option<Invitation> {
    let (room, name, agent) = offered(feed, model)?;
    Some(Invitation {
        room: room.to_owned(),
        name: name.to_owned(),
        agent: agent.to_owned(),
        proposal: feed.proposal,
    })
}

/// Whether the Add button still stands for `invite` ([`invitation`]),
/// compared in place.
pub fn invites(feed: &RoomFeed, model: &Model, invite: &Invitation) -> bool {
    feed.proposal == invite.proposal
        && offered(feed, model).is_some_and(|(room, name, agent)| {
            room == invite.room && name == invite.name && agent == invite.agent
        })
}

/// The room, the proposed name and the one Alfonso of that name the room
/// could take, for [`invitation`].
fn offered<'a>(feed: &'a RoomFeed, model: &'a Model) -> Option<(&'a str, &'a str, &'a str)> {
    let (room, name) = proposed_invite(feed)?;
    let read = feed.read.as_ref()?.as_ref().ok()?;
    if !read.can_post {
        return None;
    }
    let mut named = model
        .agents
        .iter()
        .filter(|agent| agent.name == name && !seated(feed, &agent.id))
        .map(|agent| agent.id.as_str());
    let agent = named.next()?;
    if named.any(|other| other != agent) {
        return None;
    }
    Some((room, name, agent))
}

/// Whether the Alfonso `agent` already belongs to the room `feed` shows,
/// in it now or not.
fn seated(feed: &RoomFeed, agent: &str) -> bool {
    matches!(&feed.read, Some(Ok(read)) if read
        .members
        .iter()
        .any(|member| member.agent.as_deref() == Some(agent)))
}

/// Whether `fleet` still lists `invite`'s Alfonso under the invitation's
/// name, and gives that name to no other Alfonso the room `feed` shows
/// could take. The model is built from the fleet only after a batch of
/// changes from the connection lands, so an Alfonso renamed or dropped by
/// one change and put back by the next one in the same batch is seen in
/// the fleet, never in the model. A fleet that has never been read, as in
/// the app's built-in sample with no connection, leaves the model to
/// decide; once read, a fleet stays read.
pub fn fleet_agrees(feed: &RoomFeed, invite: &Invitation, fleet: &Fleet) -> bool {
    if !fleet.read {
        return true;
    }
    fleet.name(&invite.agent) == Some(invite.name.as_str())
        && fleet.agents.values().all(|agent| {
            agent.agent_id == invite.agent
                || agent.display_name != invite.name
                || seated(feed, &agent.agent_id)
        })
}

/// What adding the named Alfonso to this room is to the input gate.
pub fn invite_operation(room: &str, name: &str) -> Operation {
    Operation {
        kind: "rooms.invite",
        target: format!("{room}/{name}"),
        choice: "invite".into(),
    }
}

/// What removing the named Alfonso from this room is to the input gate.
pub fn remove_operation(room: &str, name: &str) -> Operation {
    Operation {
        kind: "rooms.remove",
        target: format!("{room}/{name}"),
        choice: "remove".into(),
    }
}

/// What the Members pane says after adding an Alfonso.
pub fn added(name: &str) -> String {
    format!("{name} was added.")
}

/// What the Members pane says after removing an Alfonso.
pub fn removed(name: &str) -> String {
    format!("{name} was removed.")
}

/// Only a member who is an Alfonso and not the chair or the person can be removed.
pub fn removable(member: &Member) -> bool {
    member.agent.is_some() && member.role != "chair" && member.identity.harness != PERSON
}

/// Moves the Members cursor, starting at the end it steps from and never wrapping.
pub fn step_member(feed: Option<&RoomFeed>, cursor: Option<usize>, by: isize) -> Option<usize> {
    let count = feed
        .and_then(|f| f.read.as_ref()?.as_ref().ok())
        .map_or(0, |read| read.members.len());
    step_index(count, cursor, by)
}

/// The actions of the Members pane's own shortcuts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MembersKey {
    /// Open the dialog that picks an Alfonso to add.
    Invite,
    /// Confirm the proposed invitation.
    Confirm,
    /// Drop the proposed invitation.
    Cancel,
    /// Remove the cursor's member if allowed.
    Remove,
}

/// Resolves the Members pane's shortcuts other than cursor navigation.
pub fn members_key(key: &str) -> Option<MembersKey> {
    match key {
        "i" => Some(MembersKey::Invite),
        "a" => Some(MembersKey::Confirm),
        "c" => Some(MembersKey::Cancel),
        "x" | "delete" | "backspace" => Some(MembersKey::Remove),
        _ => None,
    }
}

/// A full Members list, with the controls and rows to draw in that order.
pub struct MemberList {
    /// The caption's words: how many members, and how many are in the room
    /// when some are not.
    pub count: String,
    /// Whether the room allows the person to bring in another Alfonso.
    pub can_invite: bool,
    /// The question shown after picking an Alfonso to add.
    pub proposal: Option<String>,
    /// The result of the person's last addition or removal in this room.
    pub outcome: Option<String>,
    pub rows: Vec<MemberRow>,
}

/// The Members pane at its measured size.
pub enum Members {
    /// The reading words, or the read's failure sentence when nothing is held.
    Notice(String),
    /// A short strip showing the total and the number presently in the room.
    Strip(String),
    /// A caption and member rows, including a zero caption for an answered empty read.
    Rows(MemberList),
}

/// A member's row, including the label and target of its remove button if any.
pub struct MemberRow {
    pub name: String,
    /// The Alfonso whose avatar the row shows, if it can be found in the fleet.
    pub agent: Option<Agent>,
    /// Whether the member is presently in the room.
    pub entered: bool,
    /// The role printed beside the chair's name, absent for other members.
    pub role: Option<&'static str>,
    /// The keyboard cursor is on this row.
    pub selected: bool,
    pub remove: Option<(String, Member)>,
}

/// Room for the Members title and a long count with three digits on either side.
pub const MEMBERS_LONG_COUNT_AT: f32 = 220.;

/// The Members pane's caption: omit the in-room count if everybody is in.
pub fn members_caption(total: usize, inside: usize, width: f32) -> String {
    if inside == total {
        total.to_string()
    } else {
        members_count(total, inside, width)
    }
}

fn members_count(total: usize, inside: usize, width: f32) -> String {
    if width < MEMBERS_LONG_COUNT_AT {
        format!("{total} · {inside} in")
    } else {
        format!("{total} · {inside} in the room")
    }
}

/// The feed belonging to the picked room, never the previous room's feed.
pub fn picked_feed<'a>(
    rooms: &Rooms,
    held: Option<&str>,
    feed: &'a RoomFeed,
) -> Option<&'a RoomFeed> {
    let room = picked(rooms, held)?;
    (feed.room.as_deref() == Some(room.id.as_str())).then_some(feed)
}

/// Decides what the Members pane draws from the room held, its size and cursor.
/// With no room picked the pane has not read anything, just as before a first reply.
pub fn members(
    feed: Option<&RoomFeed>,
    model: &Model,
    w: f32,
    h: f32,
    cursor: Option<usize>,
) -> Members {
    let Some(feed) = feed else {
        return Members::Notice(READING.into());
    };
    let read = match &feed.read {
        Some(Ok(read)) => read,
        Some(Err(reason)) => return Members::Notice(reason.clone()),
        None => return Members::Notice(READING.into()),
    };
    let inside = read.members.iter().filter(|member| member.entered).count();
    if h < STRIP_BELOW {
        return Members::Strip(members_count(read.members.len(), inside, w));
    }
    Members::Rows(MemberList {
        count: members_caption(read.members.len(), inside, w),
        can_invite: read.can_post,
        proposal: feed
            .inviting
            .as_ref()
            .map(|name| format!("Add {name} to this room?")),
        outcome: feed.membership.clone(),
        rows: member_order(Some(feed))
            .into_iter()
            .enumerate()
            .map(|(index, member)| {
                let name = shown_name(&member).to_owned();
                MemberRow {
                    agent: member
                        .agent
                        .as_deref()
                        .and_then(|id| model.agent(id))
                        .cloned(),
                    entered: member.entered,
                    role: (member.role == "chair").then_some("chair"),
                    selected: cursor == Some(index),
                    remove: removable(&member)
                        .then(|| (format!("Remove {name} from this room"), member)),
                    name,
                }
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests;
