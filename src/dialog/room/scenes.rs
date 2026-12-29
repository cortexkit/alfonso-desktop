//! Invented room history for the dialog's pictures and window tests.

use alfonso_core::wire::rooms::{Happening, Identity, Member, Room, RoomEvent, RoomRead};

use super::{Open, Woke, install};
use crate::{App, panes::room_posts};

pub(crate) const LONG: &str = "rehearsal-notes";
pub(crate) const SHORT: &str = "friday-rehearsal";
pub(crate) const LOCKED: &str = "closed-rehearsal";
const LOST: &str = "unlisted-rehearsal";
const TEXT: &str =
    "The **Friday rehearsal** moved to the gallery. Please leave the side door clear.";

pub(crate) fn event(seq: u64, at: i64, author: Identity) -> RoomEvent {
    let body = match seq % 5 {
        1 => {
            "The small gallery is free on Friday. The acoustics are better near its front windows."
        }
        2 => "I’ll bring the sign-in sheet and put it next to the green bench.",
        3 => {
            "We found a dry route from the station. The west door is wide enough for the folding tables."
        }
        4 => "Could someone bring a spare stand? The music slips when the back doors open.",
        _ => {
            "Leave the lanterns on the shelf for the late group. The next rehearsal starts in the morning."
        }
    };
    RoomEvent {
        seq,
        send_id: None,
        at: Some(at),
        author: Some(author.into()),
        written_on: None,
        what: Happening::Post {
            text: format!("{body} \n\nRehearsal note {seq}."),
            reply_to: (seq.is_multiple_of(3) && seq > 1).then(|| seq - 1),
            urgent: false,
            verified_words: Vec::new(),
        },
        deliver: None,
    }
}

pub(crate) fn seed(s: &mut App, id: &str, first: u64, last: u64, can_post: bool) {
    let names = [
        "Scout", "Finch", "Harbor", "Aster", "Cedar", "Fable", "Grove", "Haven", "Laurel", "Maple",
        "Robin",
    ];
    let names = if id == LONG { &names[..] } else { &names[..3] };
    let members = names
        .iter()
        .map(|&name| Member {
            identity: Identity {
                harness: "opencode".into(),
                session: name.to_lowercase(),
            },
            name: name.into(),
            agent: None,
            role: "member".into(),
            entered: true,
        })
        .collect::<Vec<_>>();
    let now = s.model.now;
    let read = RoomRead {
        events: (first..=last)
            .map(|seq| {
                let who = members[(seq as usize) % 3].identity.clone();
                let at = now - ((last - seq) as i64 + 1) * 60_000;
                event(seq, at, who)
            })
            .collect(),
        members,
        served: last,
        can_post,
    };
    let room = Room {
        id: id.into(),
        title: match id {
            SHORT => "Friday rehearsal",
            LOCKED => "Rehearsal programme",
            _ => "Rehearsal notes: the gallery and the programme",
        }
        .into(),
        mode: "channel".into(),
        state: if can_post { "active" } else { "adjourned" }.into(),
        member_count: Some(names.len() as u64),
        can_post,
        head_seq: last,
        updated_at: Some(now),
        unread: Some(0),
        mentions: Some(0),
        hub_fault: None,
    };
    s.data.rooms.read = true;
    s.data.rooms.rows.insert(id.into(), room.clone());
    let (feed, writes) = s.data.sample_room_feed(id);
    feed.begin_follow(writes, &room);
    feed.apply_follow(writes, id, Ok((read, Vec::new())), None);
    *s.data.room_rows_version += 1;
}

pub(crate) fn stage(
    s: &mut App,
    room: &str,
    at: Option<u64>,
    woke: Option<Woke>,
    fallback: Option<&str>,
) {
    install(
        s,
        s.windows.first_id(),
        Open {
            room: room.into(),
            at,
            woke,
            fallback: fallback.map(str::to_owned),
        },
        None,
    );
}

fn wake(s: &App, name: &str) -> Woke {
    Woke {
        line: alfonso_core::panes::words::woke_line(
            name,
            &alfonso_core::model::clock(s.model.now, s.zone()),
            sentences::Language::English,
        ),
    }
}

pub(crate) fn middle(s: &mut App) {
    seed(s, LONG, 1, 96, true);
    stage(s, LONG, Some(44), Some(wake(s, "Clio")), None);
}

pub(crate) fn newest(s: &mut App) {
    seed(s, SHORT, 1, 3, true);
    room_posts::quote_scene(
        s,
        SHORT,
        &[(
            "About the route:\n",
            "The west door is wide enough for the folding tables.",
        )],
        "I’ll put up a sign by the door.",
    );
    stage(s, SHORT, None, None, None);
}

pub(crate) fn earlier(s: &mut App) {
    seed(s, LONG, 72, 96, true);
    s.data.sample_room_feed(LONG).0.reading_older = true;
    stage(s, LONG, Some(12), None, None);
}

pub(crate) fn locked(s: &mut App) {
    seed(s, LOCKED, 1, 5, false);
    stage(s, LOCKED, Some(3), None, None);
}

pub(crate) fn over_rooms(s: &mut App) {
    seed(s, LONG, 1, 55, true);
    s.show_view_keyed("Rooms");
    s.windows.scene_mut().panes.room_list.pick(LONG.into());
    stage(s, LONG, Some(28), Some(wake(s, "Clio")), None);
}

pub(crate) fn unavailable(s: &mut App) {
    s.data.rooms.read = true;
    stage(s, LOST, Some(17), None, None);
}

pub(crate) fn fallback(s: &mut App) {
    s.data.rooms.read = true;
    stage(s, LOST, Some(17), None, Some(TEXT));
}

pub(crate) fn long_words(s: &mut App) {
    seed(s, LONG, 1, 16, true);
    s.data.rooms.rows.get_mut(LONG).unwrap().title =
        "SupercalifragilisticCartographySynchronizationAcrossTheNorthernPass".into();
    let read = s
        .data
        .sample_room_feed(LONG)
        .0
        .read
        .as_mut()
        .unwrap()
        .as_mut()
        .unwrap();
    for member in &mut read.members {
        member.name = "WonderfullyLongUnbrokenNameOfTheKeeperOfTheGalleryAndItsProgramme".into();
    }
    stage(
        s,
        LONG,
        Some(12),
        Some(wake(
            s,
            "UnusuallyLongNameForAnAlfonsoOnTheRehearsalCommittee",
        )),
        None,
    );
}

pub(crate) fn long_reason(s: &mut App) {
    seed(s, LOCKED, 1, 5, false);
    s.data.sample_room_feed(LOCKED).0.read = Some(Err("TheRoomCouldNotBeReadBecauseTheRehearsalProgrammeFromTheNeighbourhoodAcrossTheRiverIsTemporarilyUnavailable".into()));
    stage(s, LOCKED, Some(3), None, Some(TEXT));
}
