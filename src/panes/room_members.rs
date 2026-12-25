//! Draw the people and Alfonsos in the room picked in the Rooms list.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::{Rc, Weak};

use alfonso_core::gate::Press;
use alfonso_core::model::Model;
use alfonso_core::panes::rooms::{self as rules, MemberRow, Members, MembersKey};
use alfonso_core::wire::{
    Op, attempt,
    rooms::{Member, Room, RoomFeed, keyed_invite_params, remove_params},
};
use rune::{Color, Cursor, El, Key, KeyEvent, Mods, Tx, col, row};

use super::room_list::{END, scroll, step_key, strip, words};
use super::{Drawn, GUTTER, notice, room};
use crate::icons;
use crate::shown::Shown;
use crate::source::Data;
use crate::source::screen_reader::{Target, perform};
use crate::state::{App, InWindow, Which, WindowId};
use crate::ui::action::Painted;
use crate::ui::scale::{RADIUS_CARD, S4, S6, S8};
use crate::ui::{REGULAR, SEMIBOLD, avatar, icon};
use crate::views::Component;

/// What the computer check asks before an invitation goes. It names no
/// Alfonso and no room: the window alone keeps what was pressed.
const INVITE_SUMMARY: &str = "Add the selected Fonso to the room";
/// What the computer check asks before a removal goes, naming no one.
const REMOVE_SUMMARY: &str = "Remove the selected Fonso from the room";

/// Each Members pane's cursor, and which panes drew Add. Each window keeps
/// its own, in its `PaneViews`.
#[derive(Default)]
pub struct State {
    cursors: HashMap<u64, usize>,
    /// Members panes that drew Add: `i` must not open a picker from a count-only pane.
    add_shown: RefCell<HashSet<u64>>,
    /// Members panes whose last draw listed the members, with a proposal's
    /// Add and each removable member's cross. Adding and removing act only
    /// from such a pane, never from one that shows only a count.
    rows_shown: RefCell<HashSet<u64>>,
    /// Each pane's last drawn Add button and crosses.
    controls: RefCell<HashMap<u64, Controls>>,
}

/// The Add button and the crosses one Members pane drew last. Each sits in
/// a parent keyed by its revision ([`Painted`]), a count that says nothing
/// of its target, so a click held while the target changed, or a key
/// queued before the new button was painted, never acts on the new
/// target. The buttons' own keys and places stay the same for focus and
/// the arrow keys.
#[derive(Default)]
struct Controls {
    add: Weak<Painted<Option<Invite>>>,
    /// The crosses by row, none where a row has no cross.
    crosses: Vec<Weak<Painted<Removal>>>,
    /// Counts the targets the pane's buttons were drawn for.
    revision: u64,
}

/// The words [`Painted::bind`] compares, the same for every Add button.
const ADD: &str = "add";
/// The same for every cross.
const CROSS: &str = "remove";

/// What a drawn Add button invites: the invitation, in the room it names
/// under the title the room had.
#[derive(Clone, PartialEq)]
struct Invite {
    title: String,
    invitation: rules::Invitation,
}

/// What a drawn cross removes: the member ([`rules::same_member`]) in the
/// room `room` under the title it had.
#[derive(Clone)]
struct Removal {
    room: String,
    title: String,
    member: Member,
}

impl PartialEq for Removal {
    fn eq(&self, other: &Self) -> bool {
        self.room == other.room
            && self.title == other.title
            && rules::same_member(&self.member, &other.member)
    }
}

/// The refused invitations and leaves Members pane `pane` offers Dismiss
/// for, by the request each was sent under. A pane too small for its list
/// draws none. The status bar asks while the window is drawn, when Rune
/// tells the pane's size. A key asks between two draws, when Rune doesn't,
/// so it goes by whether the last draw listed the members.
pub(super) fn dismissals(s: &InWindow, pane: u64) -> Vec<String> {
    let refused: Vec<_> = refused(s)
        .into_iter()
        .filter_map(|status| status.dismiss)
        .map(|key| key.send_id)
        .collect();
    let listed = &s.window().panes.room_members.rows_shown;
    let size = room(pane).or_else(|| listed.borrow().contains(&pane).then_some([f32::MAX; 2]));
    let Some([w, h]) = size.filter(|_| !refused.is_empty()) else {
        return Vec::new();
    };
    match rules::members(picked_feed(s, s.id()), &s.model, w, h, None) {
        Members::Rows(_) => refused,
        _ => Vec::new(),
    }
}

/// The statuses of the picked room's invitations and leaves that Members
/// lists: none while a Room pane shows, which lists them itself.
fn refused(s: &InWindow) -> Vec<alfonso_core::panes::room::shared::Delivery> {
    let window = s.id();
    let listed = s
        .shown_panes(window)
        .iter()
        .any(|(_, pane)| *pane == Component::Room);
    if listed || picked_feed(s, window).is_none() {
        return Vec::new();
    }
    let Some(room) = s.data.selected_room(s.window().panes.room_list.held()) else {
        return Vec::new();
    };
    alfonso_core::panes::room::shared::membership_deliveries(
        s.data.room_with_hub(&room.id),
        s.data.room_writes.pending(&room.id),
        &room.id,
        room.mode == "meeting",
        &s.data.room_dismissals,
    )
}

/// Draws the Members pane, using only the feed of the room currently picked.
pub fn pane(s: &InWindow, pane: u64) -> Option<Drawn> {
    let window = s.id();
    if s.picked_room_id(window)
        .is_some_and(|id| s.data.room_feed_refused(id))
    {
        return Some(notice(
            s,
            pane,
            Component::RoomMembers,
            alfonso_core::panes::room::UNREADABLE_ROOM,
        ));
    }
    // Without a room there is no read to wait for, so the pane says what the
    // posts beside it say.
    if s.picked_room_id(window).is_none()
        && let Some(words) = alfonso_core::panes::room::before_room(&s.data.rooms, false)
    {
        return Some(notice(s, pane, Component::RoomMembers, words));
    }
    let p = &s.palette;
    let [w, h] = room(pane)?;
    let feed = picked_feed(s, window);
    let own = &s.window().panes.room_members;
    let members = rules::members(feed, &s.model, w, h, own.cursors.get(&pane).copied());
    if matches!(&members, Members::Rows(list) if list.can_invite) {
        own.add_shown.borrow_mut().insert(pane);
    } else {
        own.add_shown.borrow_mut().remove(&pane);
    }
    if matches!(&members, Members::Rows(_)) {
        own.rows_shown.borrow_mut().insert(pane);
    } else {
        own.rows_shown.borrow_mut().remove(&pane);
    }
    let list = match members {
        Members::Notice(reason) => return Some(notice(s, pane, Component::RoomMembers, &reason)),
        Members::Strip(summary) => {
            let summary = words(summary, 12.5, REGULAR, p.ink_2)
                .min_w(0.)
                .shrink()
                .truncate();
            return Some(strip(rules::MEMBERS_TITLE, summary, p));
        }
        Members::Rows(list) => list,
    };
    let mut controls = own.controls.borrow_mut();
    let controls = controls.entry(pane).or_default();
    let held = s.window().panes.room_list.held();
    let shown_room = feed.and_then(|feed| Some((s.data.selected_room(held)?, feed)));
    let mut body = col().w_full().min_w(0.).px(GUTTER).pb(END);
    if list.can_invite {
        body = body.child(
            row().pb(S6).child(
                words(rules::INVITE_TEXT, 12.5, SEMIBOLD, p.ink_2)
                    .nowrap()
                    .key(format!("invite-member-{pane}"))
                    .role("button")
                    .label(rules::INVITE_LABEL)
                    .focusable(true)
                    .press_on_return()
                    .cursor(Cursor::Pointer)
                    .on_press(|s: &mut App, tx: &mut Tx| {
                        super::commands::open_invitees(s, tx.window_key())
                    }),
            ),
        );
    }
    if let Some(question) = list.proposal {
        let action = shown_room.and_then(|(room, feed)| {
            Some(Invite {
                title: room.title.clone(),
                invitation: rules::invitation(feed, &s.model)?,
            })
        });
        let drawn = Painted::bind(&mut controls.add, &mut controls.revision, action, ADD);
        let revision = drawn.revision;
        body = body.child(
            row()
                .min_w(0.)
                .shrink()
                .pb(S6)
                .gap(S8)
                .center_y()
                .child(
                    words(question, 12.5, REGULAR, p.ink)
                        .grow(1.)
                        .shrink()
                        .min_w(0.)
                        .wrap(),
                )
                .child(
                    row().key(format!("member-add-{revision}")).child(
                        words(rules::CONFIRM_INVITE, 12.5, SEMIBOLD, p.main_ink)
                            .nowrap()
                            .key(format!("confirm-member-{pane}"))
                            .drawn_rect_into(&drawn.rect)
                            .role("button")
                            .label(rules::CONFIRM_INVITE)
                            .focusable(true)
                            .press_on_return()
                            .px(S8)
                            .py(3.)
                            .fill(p.main_fill)
                            .radius(6.)
                            .cursor(Cursor::Pointer)
                            .on_press(move |s: &mut App, tx: &mut Tx| {
                                if drawn.painted()
                                    && let Some(invite) = &drawn.action
                                {
                                    confirm(s, pane, invite, tx);
                                }
                            }),
                    ),
                )
                .child(
                    words(rules::CANCEL_INVITE, 12.5, REGULAR, p.ink_3)
                        .nowrap()
                        .key(format!("cancel-member-{pane}"))
                        .role("button")
                        .label(rules::CANCEL_INVITE)
                        .focusable(true)
                        .press_on_return()
                        .cursor(Cursor::Pointer)
                        .on_press(move |s: &mut App| cancel(s, window)),
                ),
        );
    } else {
        // An Add drawn again later starts under a new revision.
        controls.add = Weak::new();
    }
    if let Some(outcome) = list.outcome {
        body = body.child(words(outcome, 12., REGULAR, p.ink_2).wrap().pb(S6));
    }
    // The Room pane also lists these writes. When it isn't on screen,
    // Members still shows the outcome of the invitation it offered.
    body = body.children(refused(s).into_iter().map(|status| {
        super::room_posts::shared::delivery(
            s,
            pane,
            "member-write",
            status,
            None,
            alfonso_core::panes::room::shared::DISMISS,
        )
        .pb(S6)
    }));
    let mut last = std::mem::take(&mut controls.crosses).into_iter();
    body = body.children(list.rows.into_iter().enumerate().map(|(index, member)| {
        // The cross drawn before on the same row, kept only for the same
        // member in the same room.
        let mut slot = last.next().unwrap_or_default();
        let cross = member
            .remove
            .as_ref()
            .zip(shown_room)
            .map(|((_, target), (room, _))| {
                let action = Removal {
                    room: room.id.clone(),
                    title: room.title.clone(),
                    member: target.clone(),
                };
                Painted::bind(&mut slot, &mut controls.revision, action, CROSS)
            });
        controls
            .crosses
            .push(if cross.is_some() { slot } else { Weak::new() });
        member_row(s, pane, index, member, cross)
    }));
    Some(Drawn {
        recessed: false,
        column: None,
        body: scroll(format!("members-{pane}"), h).child(body),
        count: Some(list.count),
        bare: false,
        trailing: None,
    })
}

fn member_row(
    s: &InWindow,
    pane: u64,
    index: usize,
    member: MemberRow,
    cross: Option<Rc<Painted<Removal>>>,
) -> El {
    let p = &s.palette;
    // The member the arrows reached shows its ring, and its remove control,
    // only while the pane holds the keyboard.
    let ringed = member.selected && super::shows_ring(s, pane);
    let portrait = match member.agent {
        Some(agent) => avatar(s, &agent, 20.),
        None => row()
            .size(20., 20.)
            .center()
            .radius(10.)
            .fill(p.sheet_3)
            .child(icon(&icons::USER, 12., p.ink_3)),
    };
    let mut view = row()
        .key(format!("room-member-{pane}-{index}"))
        .hover_group()
        .focus_selected(member.selected)
        .w_full()
        .min_w(0.)
        .shrink()
        .center_y()
        .px(S6)
        .py(S4)
        .gap(S8)
        .radius(RADIUS_CARD)
        .border(
            1.,
            if ringed {
                p.picked_rule
            } else {
                Color::TRANSPARENT
            },
        )
        .border_layout()
        .child(portrait)
        .child(
            words(
                member.name,
                12.5,
                REGULAR,
                if member.entered { p.ink } else { p.ink_3 },
            )
            .grow(1.)
            .shrink()
            .min_w(0.)
            .truncate(),
        );
    if let Some(role) = member.role {
        view = view.child(words(role, 11., REGULAR, p.ink_3).nowrap());
    }
    if let (Some((label, _)), Some(drawn)) = (member.remove, cross) {
        let revision = drawn.revision;
        let remove = row()
            .key(format!("remove-member-{pane}-{index}"))
            .drawn_rect_into(&drawn.rect)
            .size(22., 22.)
            .center()
            .radius(6.)
            .role("button")
            .label(label)
            .hover(p.sheet_3)
            .hover_group()
            .cursor(Cursor::Pointer)
            .on_press(move |s: &mut App, tx: &mut Tx| {
                if drawn.painted() {
                    remove(s, pane, &drawn.action, None, tx);
                }
            })
            .child(icon(&icons::X, 13., p.ink_3).group_color(p.ink));
        // Reserve the button's slot even when the pointer and cursor are elsewhere.
        let remove = if ringed {
            remove
        } else {
            remove.group_opacity(0., 1.)
        };
        view = view.child(row().key(format!("member-remove-{revision}")).child(remove));
    }
    view
}

fn picked_feed(s: &App, which: impl Which) -> Option<&RoomFeed> {
    rules::picked_feed(
        &s.data.rooms,
        s.windows.get(which).panes.room_list.held(),
        s.picked_room_feed(which),
    )
}

/// The room the window `owner` picked in its room list, if it picked one.
fn held_room(s: &App, owner: WindowId) -> Option<String> {
    s.windows
        .get(owner)
        .panes
        .room_list
        .held()
        .map(str::to_owned)
}

/// The room a window that picked `held` in its room list shows, and that
/// room's feed, found as [`picked_feed`] finds them but from the
/// connection's data alone, as a check sees each change that lands.
fn shown_in<'a>(data: &'a Data, held: Option<&str>) -> Option<(&'a Room, &'a RoomFeed)> {
    let room = data.selected_room(held)?;
    let feed = rules::picked_feed(&data.rooms, held, data.room_feed(&room.id))?;
    Some((room, feed))
}

/// The versions of everything an invitation or a removal is read from:
/// the room list and the rooms that stand in for one of its rooms, every
/// room's feed, and the fleet, which names the Alfonsos. A check waiting
/// on one looks at what it was pressed for again only when one of these
/// has moved; a move alone ends nothing.
fn versions(data: &Data) -> [u64; 5] {
    [
        Shown::version(&data.rooms),
        Shown::version(&data.room_pending_creates),
        Shown::version(&data.repairing_room),
        data.room_feeds_version(),
        Shown::version(&data.fleet),
    ]
}

/// Whether Members pane `pane` in the window `owner` lists the members of
/// the room it shows, with nothing open over it: adding and removing act
/// only then.
fn presents(s: &App, owner: WindowId, pane: u64) -> bool {
    let state = s.windows.get(owner);
    state.dialog.is_none()
        && state.menu.is_none()
        && s.shown_panes(owner)
            .contains(&(pane, Component::RoomMembers))
        && state.panes.room_members.rows_shown.borrow().contains(&pane)
}

/// Whether a window that picked `held` still offers `invite` there: the
/// same room under the same title, and the same proposal of the same
/// Alfonso, whom the fleet, once read, still lists under that name.
/// Compared in place.
fn invite_holds(data: &Data, model: &Model, held: Option<&str>, invite: &Invite) -> bool {
    shown_in(data, held).is_some_and(|(room, feed)| {
        room.title == invite.title
            && rules::invites(feed, model, &invite.invitation)
            && rules::fleet_agrees(feed, &invite.invitation, &data.fleet)
    })
}

/// Whether Members pane `pane` in the window `owner` still offers `invite`
/// with its Add button.
fn offers_invite(s: &App, owner: WindowId, pane: u64, invite: &Invite) -> bool {
    presents(s, owner, pane)
        && invite_holds(
            &s.data,
            &s.model,
            s.windows.get(owner).panes.room_list.held(),
            invite,
        )
}

/// A press on Add, or its key, in Members pane `pane`, where it was drawn
/// for `invite`. The person's own pointer or keyboard sends the invitation
/// at once; any other press first asks the computer check, and the
/// invitation goes once that is confirmed, if the pane still offers that
/// very invitation ([`perform`]).
fn confirm(s: &mut App, pane: u64, invite: &Invite, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !offers_invite(s, window, pane, invite) {
        return;
    }
    let press = if tx.key_repeat() {
        Press::Refused
    } else {
        s.press_kind("add member", tx)
    };
    let held = held_room(s, window);
    let mut seen = versions(&s.data);
    let arrived = invite.clone();
    let arrival = move |data: &Data, model: &Model| {
        let now = versions(data);
        if now == seen {
            return true;
        }
        seen = now;
        invite_holds(data, model, held.as_deref(), &arrived)
    };
    let current = {
        let reviewed = invite.clone();
        move |s: &App, owner: WindowId| {
            offers_invite(s, owner, pane, &reviewed).then(|| {
                let invitation = &reviewed.invitation;
                rules::invite_operation(&invitation.room, &invitation.name)
            })
        }
    };
    let rules::Invitation {
        room,
        name,
        proposal,
        ..
    } = invite.invitation.clone();
    perform(
        s,
        tx,
        "room-member-invite",
        INVITE_SUMMARY.into(),
        press,
        Target::new(current, arrival),
        move |s, _| {
            // The proposal ends with the invitation it became, and only
            // then.
            s.data.update_room_feed(&room, |feed, _| {
                if feed.proposal == proposal {
                    rules::cancel_invite(feed);
                }
            });
            s.room_member(
                Op::CoreRoomInvite,
                &room,
                keyed_invite_params(&room, &name, &attempt().1),
                rules::added(&name),
            );
        },
    );
}

fn cancel(s: &mut App, which: impl Which) {
    if let Some(room) = s.picked_room_id(which).map(str::to_owned) {
        s.data
            .update_room_feed(&room, |feed, _| rules::cancel_invite(feed));
    }
}

/// Whether a window that picked `held` still lists `removal`'s member for
/// removal, in the same room under the same title, and, for a removal by
/// key, still on the row `selection` the keyboard reached. Compared in
/// place.
fn removal_holds(
    data: &Data,
    held: Option<&str>,
    removal: &Removal,
    selection: Option<usize>,
) -> bool {
    shown_in(data, held).is_some_and(|(room, feed)| {
        room.id == removal.room
            && room.title == removal.title
            && rules::lists_removable(feed, &removal.member)
            && selection.is_none_or(|at| rules::row_of(feed, &removal.member) == Some(at))
    })
}

/// Whether Members pane `pane` in the window `owner` still offers
/// `removal` with its cross, and, for a removal by key, with the keyboard
/// still on the row `selection`. A cross does not depend on the keyboard.
fn offers_removal(
    s: &App,
    owner: WindowId,
    pane: u64,
    removal: &Removal,
    selection: Option<usize>,
) -> bool {
    let state = s.windows.get(owner);
    presents(s, owner, pane)
        && selection.is_none_or(|at| state.panes.room_members.cursors.get(&pane) == Some(&at))
        && removal_holds(&s.data, state.panes.room_list.held(), removal, selection)
}

/// A press on a cross in Members pane `pane`, or the removal key with the
/// keyboard on that cross's row `selection`, where the cross was drawn for
/// `removal`. The person's own pointer or keyboard removes the member at
/// once; any other press first asks the computer check, and the removal
/// goes once that is confirmed, if the pane still offers that very removal
/// ([`perform`]).
fn remove(s: &mut App, pane: u64, removal: &Removal, selection: Option<usize>, tx: &mut Tx) {
    let window = s.windows.id_of(tx.window_key());
    if !offers_removal(s, window, pane, removal, selection) {
        return;
    }
    let press = if tx.key_repeat() {
        Press::Refused
    } else {
        s.press_kind("remove member", tx)
    };
    let held = held_room(s, window);
    let mut seen = versions(&s.data);
    let arrived = removal.clone();
    let arrival = move |data: &Data, _: &Model| {
        let now = versions(data);
        if now == seen {
            return true;
        }
        seen = now;
        removal_holds(data, held.as_deref(), &arrived, selection)
    };
    let current = {
        let reviewed = removal.clone();
        move |s: &App, owner: WindowId| {
            offers_removal(s, owner, pane, &reviewed, selection)
                .then(|| rules::remove_operation(&reviewed.room, &reviewed.member.name))
        }
    };
    let (room, name) = (removal.room.clone(), removal.member.name.clone());
    perform(
        s,
        tx,
        "room-member-remove",
        REMOVE_SUMMARY.into(),
        press,
        Target::new(current, arrival),
        move |s, _| {
            let params = remove_params(&room, &name, &attempt().1);
            s.room_member(Op::CoreRoomRemove, &room, params, rules::removed(&name));
        },
    );
}

/// A key pressed while the Members pane holds the keyboard.
pub fn key(s: &mut App, pane: u64, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    if let Some(by) = step_key(&ev.key) {
        let window = s.windows.id_of(tx.window_key());
        let current = s
            .windows
            .get(window)
            .panes
            .room_members
            .cursors
            .get(&pane)
            .copied();
        if let Some(next) = rules::step_member(picked_feed(s, window), current, by) {
            let own = &mut s.windows.get_mut(window).panes.room_members;
            own.cursors.insert(pane, next);
        }
        return true;
    }
    let key = match &ev.key {
        Key::Text(letter) => letter,
        Key::Delete => "delete",
        Key::Backspace => "backspace",
        _ => return false,
    };
    match rules::members_key(key) {
        Some(MembersKey::Invite) => {
            let own = &s.windows.get(tx.window_key()).panes.room_members;
            if own.add_shown.borrow().contains(&pane) {
                super::commands::open_invitees(s, tx.window_key());
            }
        }
        Some(MembersKey::Cancel) => cancel(s, tx.window_key()),
        Some(MembersKey::Confirm) => {
            // The Add button as it was painted, never one built for a
            // newer proposal that the key reached first.
            let own = &s.windows.get(tx.window_key()).panes.room_members;
            let shown = own
                .controls
                .borrow()
                .get(&pane)
                .and_then(|controls| controls.add.upgrade());
            if !tx.key_repeat()
                && let Some(drawn) = shown.filter(|drawn| drawn.painted())
                && let Some(invite) = &drawn.action
            {
                confirm(s, pane, invite, tx);
            }
        }
        Some(MembersKey::Remove) => {
            // The cross painted on the row the keyboard reached.
            let own = &s.windows.get(tx.window_key()).panes.room_members;
            let cursor = own.cursors.get(&pane).copied();
            let shown =
                cursor.and_then(|at| own.controls.borrow().get(&pane)?.crosses.get(at)?.upgrade());
            if !tx.key_repeat()
                && let Some(drawn) = shown.filter(|drawn| drawn.painted())
            {
                remove(s, pane, &drawn.action, cursor, tx);
            }
        }
        None => return false,
    }
    true
}

#[cfg(test)]
mod tests;
