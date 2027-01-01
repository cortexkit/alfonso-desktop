//! What the person's own writing in a room shows and names: the operation
//! each send names to the input gate, whether the Urgent switch is offered
//! and whether a post goes out urgent, how a post or an agreement on its way
//! reads, the lines over the message box when one did not go through, and
//! when the person's read position in the room moves.
//!
//! The requests themselves, the sends kept until their outcome is known and
//! what an outcome does to them live in [`crate::wire::rooms`]. A front end
//! draws what this says and decides none of it, so every front end tells the
//! person the same thing about the same post.

use crate::gate::Operation;
use crate::wire::Op;
use crate::wire::outbox::{SendState, Tone};
use crate::wire::rooms::{PendingSend, Room, RoomFeed, RoomRead};
use crate::wire::unsent::{COULDNT_BE_SENT, MAY_NOT_HAVE_ARRIVED, SENDING, TRY_NOW, waiting_line};

use super::mentions::{Addressing, addressing, urgency_detail};
use super::{PERSON, Post, Row, Who, body_text, day, day_of};

/// The signal the Agree button gives.
pub const AGREE: &str = "ACK_AGREE";

/// Why a room action went nowhere: the app has no connection to the module
/// that keeps rooms, so nothing left this computer.
pub const NOT_CONNECTED: &str =
    concat!(crate::module_name!(PREFRONTAL), " isn\u{2019}t connected.");

/// The key that flips the Urgent switch while the message box holds the
/// keyboard, as each system writes it. The room's message box catches it
/// itself, since it acts only while the switch is offered.
pub const URGENT_KEY: &str = if cfg!(target_os = "macos") {
    "\u{2318}U"
} else {
    "Ctrl+U"
};

/// What a post of `text` to `room` is, to the input gate: the person's
/// press authorises these words, to this room, once.
pub fn post(room: &str, text: &str) -> Operation {
    Operation {
        kind: "rooms.post",
        target: room.to_string(),
        choice: text.to_string(),
    }
}

/// What agreeing with post `seq` in `room` is, to the input gate: the
/// press authorises an agreement with that one post, once.
pub fn agree(room: &str, seq: u64) -> Operation {
    Operation {
        kind: "rooms.signal",
        target: room.to_string(),
        choice: signal_choice(AGREE, Some(seq)),
    }
}

/// A signal's kind and the post it names, as the input gate is told the
/// choice, so an agreement with one post never authorises one with another.
fn signal_choice(kind: &str, seq: Option<u64>) -> String {
    match seq {
        Some(seq) => format!("{kind} on post {seq}"),
        None => kind.to_string(),
    }
}

/// What Try again on a kept post or agreement is, to the input gate: the
/// same words, or the same signal on the same post, to the same room, as
/// the first press.
pub fn retry_pending(pending: &PendingSend) -> Operation {
    let params = &pending.params;
    Operation {
        kind: pending.op.name(),
        target: pending.room.clone(),
        choice: if pending.op == Op::CoreRoomPost {
            params["text"].as_str().unwrap_or_default().to_string()
        } else {
            signal_choice(
                params["kind"].as_str().unwrap_or_default(),
                params["seq"].as_u64(),
            )
        },
    }
}

/// Whether the posts of `room` offer Agree: the person may post there, and
/// the room runs (a channel that is active, or a meeting that convened).
pub fn offers_agree(room: &Room) -> bool {
    room.can_post && (room.state == "active" || room.state == "convened")
}

/// Whether the person agreed with `post`: the room shows their agreement,
/// or one of theirs to it is still kept (`pending`, the room's sends on
/// their way). Prefrontal has no way to take an agreement back, so Agree
/// on such a post draws as done and a press on it sends nothing.
pub fn agreed(post: &Post, pending: &[PendingSend]) -> bool {
    post.agreed || agreeing(pending).any(|seq| seq == post.seq)
}

/// The posts the person's kept agreements name, in `pending`, the room's
/// sends on their way.
pub fn agreeing(pending: &[PendingSend]) -> impl Iterator<Item = u64> + '_ {
    pending
        .iter()
        .filter(|pending| {
            pending.op == Op::CoreRoomSignal && pending.params["kind"].as_str() == Some(AGREE)
        })
        .filter_map(|pending| pending.params["seq"].as_u64())
}

/// The post the Agree key names, among `rows`: the post under the
/// pointer (`pointed`), else the post the room opened at or was taken to
/// by its number (`opened`), else the post holding the link the keyboard
/// reached (`reached`, that post's row key), else the newest post someone
/// else wrote, the one Quote takes. Only a post the room has stored
/// counts: one on its way has no number to name.
pub fn agree_target<'a>(
    rows: &'a [Row],
    pointed: Option<u64>,
    opened: Option<u64>,
    reached: Option<&str>,
) -> Option<&'a Post> {
    let stored = || {
        rows.iter().filter_map(|row| match row {
            Row::Post(post) if post.sending.is_none() => Some(post.as_ref()),
            _ => None,
        })
    };
    [pointed, opened]
        .into_iter()
        .flatten()
        .find_map(|seq| stored().find(|post| post.seq == seq))
        .or_else(|| reached.and_then(|key| stored().find(|post| post.key() == key)))
        .or_else(|| stored().rev().find(|post| !post.who.mine))
}

/// How long the first press of the Agree key waits for the second: as long as
/// a question's option waits for its own.
pub use crate::panes::ask_dialog::answer::ARMED_FOR as AGREE_ARMED_FOR;

/// What the room says after the first press of the Agree key, which only
/// names post `seq`. An agreement can't be taken back, and a letter typed
/// without looking may be meant for the message box, so the key agrees at
/// its second press.
pub fn agree_again(seq: u64) -> String {
    format!("Press A again to agree with #{seq}")
}

/// Whether a press of the Agree key agrees with post `named`, which the press
/// before it named, with the pointer on post `pointed`. The post stays the
/// one named, whatever arrives in the meantime, but a pointer that went on
/// to another post means that one, which this press then names instead.
pub fn agrees_with_named(named: u64, pointed: Option<u64>) -> bool {
    pointed.is_none_or(|pointed| pointed == named)
}

/// Joining, leaving or adjourning a room as the person: what the press is
/// to the input gate, and what the room says once it happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Act {
    /// What the press authorises, as the input gate is told it.
    pub operation: Operation,
    /// The line the room shows once the module did it.
    pub done: &'static str,
}

/// What `op`, [`Op::CoreRoomJoin`], [`Op::CoreRoomLeave`] or
/// [`Op::CoreRoomAdjourn`], is for `room`.
pub fn act(op: Op, room: &str) -> Act {
    let (kind, done) = match op {
        Op::CoreRoomJoin => ("rooms.join", "You joined the room."),
        Op::CoreRoomLeave => (
            "rooms.leave",
            "You left the room. Join it again from its menu.",
        ),
        _ => ("rooms.adjourn", "The room is adjourned."),
    };
    Act {
        operation: Operation {
            kind,
            target: room.to_string(),
            choice: kind.into(),
        },
        done,
    }
}

/// One command in the room header's menu.
pub struct MenuItem {
    /// The words the person sees.
    pub label: &'static str,
    /// What the command does; adjourning asks first.
    pub op: Op,
}

/// The room header's commands, in display order, when the header offers a menu.
pub fn menu(room: &Room) -> impl Iterator<Item = MenuItem> {
    let seat = if room.can_post {
        MenuItem {
            label: "Leave the room",
            op: Op::CoreRoomLeave,
        }
    } else {
        MenuItem {
            label: "Join the room",
            op: Op::CoreRoomJoin,
        }
    };
    let adjourn = (room.mode == "channel").then_some(MenuItem {
        label: "Adjourn the room\u{2026}",
        op: Op::CoreRoomAdjourn,
    });
    std::iter::once(seat).chain(adjourn)
}

/// The words of the question that comes before adjourning a room.
pub struct AdjournQuestion {
    /// The question naming the room.
    pub title: String,
    /// What happens once the room is adjourned.
    pub detail: &'static str,
    /// The button that leaves the room as it was.
    pub cancel: &'static str,
    /// The button that adjourns the room.
    pub confirm: &'static str,
}

/// Asks about adjourning the room with this title.
pub fn adjourn_question(title: &str) -> AdjournQuestion {
    AdjournQuestion {
        title: format!("Adjourn {title}?"),
        detail: "No one can post in it again. It stays readable.",
        cancel: "Cancel",
        confirm: "Adjourn",
    }
}

/// Whom a mention in the room can name, as the name it is sent with and,
/// for an agent, its id: an agent by its registry name, which Prefrontal
/// wakes it by, and a person by their display name. The person writing is
/// never offered. `fleet` names a registry agent by its id.
pub fn mentionable(
    read: &RoomRead,
    fleet: &dyn Fn(&str) -> Option<String>,
) -> Vec<(String, Option<String>)> {
    read.members
        .iter()
        .filter(|m| m.identity.harness != PERSON)
        .map(|m| {
            let registry = m.agent.as_deref().and_then(fleet);
            (
                registry.unwrap_or_else(|| m.name.trim().to_string()),
                m.agent.clone(),
            )
        })
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

/// The names a draft can address members by, for the Urgent switch: their
/// registry names and their display names in the room. Prefrontal wakes
/// members by display name today, and by registry name once it reads
/// mentions the way the apps draw them.
pub fn handles(read: &RoomRead, fleet: &dyn Fn(&str) -> Option<String>) -> Vec<String> {
    let mut names: Vec<String> = mentionable(read, fleet)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.extend(
        read.members
            .iter()
            .filter(|m| m.identity.harness != PERSON)
            .map(|m| m.name.trim().to_string())
            .filter(|name| !name.is_empty()),
    );
    names
}

/// Whom `draft` addresses when `room` is a channel, where a post can be
/// urgent, so the Urgent switch is offered; none when it addresses nobody or
/// the room is not a channel. In a meeting Prefrontal takes urgency only
/// from the chair, under a room policy this app does not read, so the
/// switch is not offered. `handles` are the members' names ([`handles`]).
pub fn urgency(room: &Room, draft: &str, handles: &[String]) -> Option<Addressing> {
    if room.mode != "channel" {
        return None;
    }
    Some(addressing(draft, handles)).filter(|a| *a != Addressing::Nobody)
}

/// Whether a post of `text` goes out urgent: the person turned the switch
/// on, and the switch counts for this post, as [`urgency`] says.
pub fn goes_urgent(switch_on: bool, room: &Room, text: &str, handles: &[String]) -> bool {
    switch_on && urgency(room, text, handles).is_some()
}

/// The Urgent switch's words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrgentSwitch {
    /// What the switch shows beside its bell.
    pub text: &'static str,
    /// What a screen reader calls it, with whether it is on.
    pub label: &'static str,
    /// What the post will do, and the key that flips the switch.
    pub tip: String,
}

/// The Urgent switch's words while it is `on` and the draft addresses
/// `addressing`.
pub fn urgent_switch(on: bool, addressing: Addressing) -> UrgentSwitch {
    UrgentSwitch {
        text: "Urgent",
        label: if on { "Urgent, on" } else { "Urgent, off" },
        tip: format!("{} \u{b7} {URGENT_KEY}", urgency_detail(on, addressing)),
    }
}

/// How far a post or agreement on its way got, as the line under it says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sending {
    /// The words of the line, such as "Sending…" or why it may not have
    /// arrived.
    pub line: String,
    /// Whether the line is drawn quietly, as a warning or as a failure.
    pub tone: Tone,
    /// It may not have arrived, so Try again and Discard are offered. Trying
    /// again speaks for the person; discarding only stops showing it.
    pub retry: bool,
}

/// How a kept post, or a kept agreement (the person's thumbs-up on a post),
/// in `state` reads. A post that waits for its
/// module reads as on its way until its mark shows ([`post_mark`]).
pub fn sending_status(state: &SendState) -> Sending {
    let (line, tone, retry) = match state {
        SendState::Sending | SendState::Held | SendState::TryLater(_) => {
            (SENDING.to_string(), Tone::Quiet, false)
        }
        SendState::Taken => ("Sent".to_string(), Tone::Quiet, false),
        SendState::Unknown(reason) => (
            format!("{MAY_NOT_HAVE_ARRIVED}: {reason}"),
            Tone::Warn,
            true,
        ),
        SendState::NotSent(reason) | SendState::TooManyFiles(reason) => {
            (format!("Not sent: {reason}"), Tone::Danger, false)
        }
        // These states are specific to chat sends; a room post never gets them.
        SendState::Unconfirmed => ("May not have arrived".to_string(), Tone::Warn, false),
        SendState::Moving
        | SendState::DeferredByMove
        | SendState::Elsewhere
        | SendState::Archived
        | SendState::HostRefused(_)
        | SendState::TooLong(_)
        | SendState::RunnerUnavailable
        | SendState::CheckFailed
        | SendState::CostDeclined
        | SendState::NeedsProgram(_)
        | SendState::ModelGone(_)
        | SendState::Released(_) => ("Not sent".to_string(), Tone::Danger, false),
    };
    Sending { line, tone, retry }
}

/// What a kept send that sits above the message box shows over its status
/// line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kept<'a> {
    /// A post's words, as Markdown.
    Post(&'a str),
    /// An agreement, in plain words.
    Agree(&'static str),
}

/// What `pending` shows above the message box ([`kept_above`]).
pub fn pending_row(pending: &PendingSend) -> Kept<'_> {
    if pending.op == Op::CoreRoomPost {
        Kept::Post(pending.params["text"].as_str().unwrap_or_default())
    } else {
        Kept::Agree("Agree")
    }
}

/// The kept sends to `room` that sit above the message box rather than
/// among the posts: an agreement on its way, and a post to a room whose
/// posts couldn't be read. A post to a room whose posts were read draws
/// among them as the person's own ([`with_sending`]).
pub fn kept_above<'a>(
    feed: &RoomFeed,
    pending: &'a [PendingSend],
    room: &'a str,
) -> impl Iterator<Item = &'a PendingSend> {
    let listed = matches!(feed.read, Some(Ok(_)));
    pending
        .iter()
        .filter(move |pending| pending.room == room)
        .filter(|pending| matches!(pending.op, Op::CoreRoomPost | Op::CoreRoomSignal))
        .filter(move |pending| !(listed && pending.op == Op::CoreRoomPost))
}

/// Adds the person's posts on their way to `room` after the rows read, drawn
/// as their stored copies will draw: in the run and under the day those
/// copies will take. So nothing restyles or moves when Prefrontal's copy
/// replaces one. A post on its way has no sequence yet, so its key names
/// its request.
pub fn with_sending(
    rows: &mut Vec<(String, Row)>,
    pending: &[PendingSend],
    room: &str,
    now: i64,
    zone: crate::clock::Zone,
) {
    let posts = pending
        .iter()
        .filter(|pending| pending.room == room && pending.op == Op::CoreRoomPost);
    for pending in posts {
        append_post(
            rows,
            &pending.id,
            pending.params["text"].as_str().unwrap_or_default(),
            pending.params["now"].as_i64(),
            pending.params["urgent"].as_bool().unwrap_or(false),
            now,
            zone,
        );
    }
}

/// The key of the row that shows the post on its way under `id`.
pub fn sending_key(id: &str) -> String {
    format!("sending-{id}")
}

pub(super) fn append_post(
    rows: &mut Vec<(String, Row)>,
    id: &str,
    text: &str,
    at: Option<i64>,
    urgent: bool,
    now: i64,
    zone: crate::clock::Zone,
) {
    if let Some(at) = at
        && let Some(date) = day_of(at, zone)
    {
        let key = format!("day-{date}");
        let shown = rows
            .iter()
            .rev()
            .map(|(key, _)| key)
            .find(|key| key.starts_with("day-"));
        if shown != Some(&key) {
            rows.push((key, Row::Day(day(at, now, zone))));
        }
    }
    let continues = match rows.last_mut() {
        Some((_, Row::Post(previous)))
            if previous.who.mine && previous.continues(&previous.who, at) =>
        {
            previous.last = false;
            true
        }
        _ => false,
    };
    let you = vec!["You".to_string()];
    rows.push((
        sending_key(id),
        Row::Post(Box::new(Post {
            seq: 0,
            who: Who {
                name: "You".into(),
                agent: None,
                key: PERSON.into(),
                mine: true,
            },
            written_on: None,
            first: !continues,
            last: true,
            at,
            text: body_text(text, &you).to_string(),
            quote: None,
            verified: Vec::new(),
            urgent,
            reactions: Vec::new(),
            notes: Vec::new(),
            agreed: false,
            sending: Some(id.to_string()),
        })),
    ));
}

/// The line over the message box when the person's last agreement in the
/// room shown did not go through. A post that didn't go through says so
/// itself, where its time goes ([`post_mark`]). A reason that is already a
/// whole sentence about the agreement stands alone.
pub fn not_agreed(feed: &RoomFeed) -> Option<String> {
    feed.unsignalled.as_ref().map(|reason| {
        if crate::wire::busy_write(reason)
            || reason == "This computer refused it."
            || reason == crate::wire::rooms::NOT_A_POST
        {
            reason.clone()
        } else {
            format!("Not agreed: {reason}")
        }
    })
}

/// The module that keeps rooms, as a waiting post's mark names it.
const ROOMS_MODULE: &str = "prefrontal";

/// The mark where the time of the person's own post goes once the post
/// didn't go straight through: what it says, and what a press on it and
/// its menu offer. The words follow the phone's, so a post reads the same
/// on both.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// The words of the mark.
    pub line: String,
    /// Amber while the post may still go through, brick red once refused.
    pub tone: Tone,
    /// What the mark's tooltip says.
    pub tip: String,
    /// What a screen reader calls the mark.
    pub label: String,
    /// What a press on the mark does.
    pub press: MarkPress,
    /// What the post's menu offers, in order; a press that opens a menu
    /// opens this one.
    pub menu: Vec<PostAction>,
}

/// What a press on a post's mark does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkPress {
    /// Sends the waiting post now, under its first request.
    TryNow,
    /// Opens the post's menu.
    Menu,
}

/// One command in the menu of a post that didn't go straight through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PostAction {
    /// Copies the post's words.
    CopyText,
    /// Puts the words back in the message box, after what it holds
    /// ([`super::shared::edit_text`]), and takes the post off the list.
    /// Nothing is sent.
    Edit,
    /// Takes the post off the list and out of the drafts file. Nothing is
    /// sent.
    Delete,
}

impl PostAction {
    /// The command's words in the menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::CopyText => "Copy text",
            Self::Edit => super::shared::EDIT,
            Self::Delete => super::shared::DELETE,
        }
    }
}

/// The mark of the person's own post `pending`, once it didn't go straight
/// through: it waits for its module (after
/// [`crate::wire::unsent::MARK_AFTER`]), or was refused. None while it
/// reads as on its way or sent ([`sending_status`]), and none for an
/// agreement. A post whose answer was lost waits too: Prefrontal keys a
/// post by its sendId and never posts one twice, so it has no mark that
/// says it may have arrived.
pub fn post_mark(pending: &PendingSend) -> Option<Mark> {
    if pending.op != Op::CoreRoomPost {
        return None;
    }
    if let Some(unreachable) = pending.waits() {
        let line = waiting_line(ROOMS_MODULE, unreachable);
        return Some(Mark {
            label: format!("{line}. {TRY_NOW}"),
            line,
            tone: Tone::Warn,
            tip: TRY_NOW.into(),
            press: MarkPress::TryNow,
            menu: vec![PostAction::CopyText, PostAction::Delete],
        });
    }
    match &pending.state {
        SendState::NotSent(reason) => Some(Mark {
            line: COULDNT_BE_SENT.into(),
            tone: Tone::Danger,
            tip: reason.clone(),
            label: format!("{COULDNT_BE_SENT}: {reason}"),
            press: MarkPress::Menu,
            menu: vec![PostAction::Edit, PostAction::Delete],
        }),
        _ => None,
    }
}

/// Whether `room`'s read position should move to its newest event:
/// Prefrontal counts something unread there, the window is `active`, and
/// the room shows its newest event rather than earlier posts. Never while a
/// script drives the window (`scripted`, [`crate::gate::Gate::looks_only`]):
/// pictures are taken from the person's live rooms, and a picture of a room
/// is not the person reading it.
pub fn reads_through(room: &Room, active: bool, scrolled_up: bool, scripted: bool) -> bool {
    !scripted && active && !scrolled_up && room.unread.is_some_and(|unread| unread > 0)
}

#[cfg(test)]
mod tests;
