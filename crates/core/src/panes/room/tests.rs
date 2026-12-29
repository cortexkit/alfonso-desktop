//! Rules checked without a window.

use super::*;
use crate::wire::rooms::{Identity, Member, RoomWrites};

#[test]
fn only_a_known_name_or_everyone_becomes_a_mention_chip() {
    assert!(matches!(
        mention("ALL", &[], Some("All")),
        Some(Mention::Everyone)
    ));
    assert!(matches!(
        mention("reader", &[], Some("  Reader  ")),
        Some(Mention::Person("Reader"))
    ));
    assert!(mention("unknown", &[], Some("Reader")).is_none());
}

#[test]
fn the_room_tells_unread_from_failed_and_empty_and_keeps_held_posts() {
    let mut rooms = Rooms::default();
    assert_eq!(before_room(&rooms, false), Some(READING));
    rooms.failed = Some("Agent Coordination isn’t running right now.".into());
    assert_eq!(before_room(&rooms, false), rooms.failed.as_deref());
    rooms.read = true;
    assert_eq!(before_room(&rooms, false), Some(NO_ROOMS));
    assert_eq!(before_room(&rooms, true), None);

    let mut feed = RoomFeed::default();
    let mut writes = RoomWrites::default();
    assert_eq!(history_notice(Some(&feed), false), Some(READING));
    feed.room = Some("room".into());
    feed.apply_follow(
        &mut writes,
        "room",
        Err("Agent Coordination didn’t answer in time.".into()),
        None,
    );
    assert_eq!(
        history_notice(Some(&feed), false),
        Some("Agent Coordination didn’t answer in time.")
    );
    feed.apply_follow(
        &mut writes,
        "room",
        Ok((read(Vec::new()), Vec::new())),
        None,
    );
    assert_eq!(history_notice(Some(&feed), false), Some(NOTHING_POSTED));
    assert_eq!(
        no_posts(),
        Empty::new(
            "No messages yet",
            "Posts in this room show here.",
            "Nothing posted yet.",
        )
    );
    feed.apply_follow(
        &mut writes,
        "room",
        Ok((read(vec![post(1, NOON, "alf", "one", None)]), Vec::new())),
        None,
    );
    feed.apply_follow(
        &mut writes,
        "room",
        Err("Agent Coordination didn’t answer in time.".into()),
        None,
    );
    assert_eq!(history_notice(Some(&feed), true), None);
}

const NOON: i64 = 1_793_016_000_000;
const MINUTE: i64 = 60_000;

fn id(session: &str) -> Identity {
    let harness = if session == "operator" {
        PERSON
    } else {
        "opencode"
    };
    Identity {
        harness: harness.into(),
        session: session.into(),
    }
}

const AGREE: &str = "ACK_AGREE";

#[test]
fn old_room_events_keep_their_names_when_a_member_gets_a_new_session() {
    use serde_json::json;

    let old = json!({"harness":"ck-room-seat", "sessionId":"old", "agentId":"scout"});
    let body = json!({"result": {
        "servedSeq": 4, "canPost": true,
        "snapshot": {"members":[
            {"agentId":"scout", "displayName":"Ranger",
             "identity":{"harness":"opencode", "sessionId":"new"}},
            {"agentId":"other", "displayName":"Another",
             "identity":{"harness":"ck-room-seat", "sessionId":"old"}}
        ]},
        "events":[
            {"seq":1, "kind":"invite", "body":{"target":old}, "targetLabel":"Scout",
             "author":{"harness":"ck-operator", "sessionId":"operator"}, "authorLabel":"Host"},
            {"seq":2, "kind":"enter", "author":old, "authorLabel":"Scout"},
            {"seq":3, "kind":"post", "author":old, "body":{"text":"Hello"}},
            {"seq":4, "kind":"post", "author":{"harness":"other", "sessionId":"guest"},
             "body":{"text":"Hi"}}
        ]
    }});
    let (read, errors) =
        crate::wire::rooms::decode_read(&serde_json::to_vec(&body).unwrap()).unwrap();
    assert!(errors.is_empty());
    let rows = rows_of(&read, NOON, &|_| None, Zone::Local);
    let lines: Vec<_> = rows
        .iter()
        .filter_map(|(_, row)| match row {
            Row::Events {
                kind,
                authors,
                targets,
                reasons,
            } => Some(system_line(kind, authors, targets, reasons)),
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["You invited Scout", "Scout joined"]);
    let posts = posts(&rows);
    assert_eq!(posts[0].who.agent.as_deref(), Some("scout"));
    assert_eq!(posts[0].who.name, "Ranger");
    assert_eq!(posts[1].who.name, "guest");
}

fn event(seq: u64, at: i64, author: &str, what: Happening) -> RoomEvent {
    RoomEvent {
        seq,
        send_id: None,
        at: Some(at),
        author: Some(id(author).into()),
        written_on: None,
        what,
        deliver: None,
    }
}

fn post(seq: u64, at: i64, author: &str, text: &str, reply_to: Option<u64>) -> RoomEvent {
    event(
        seq,
        at,
        author,
        Happening::Post {
            text: text.into(),
            reply_to,
            urgent: false,
            verified_words: Vec::new(),
        },
    )
}

fn read(events: Vec<RoomEvent>) -> RoomRead {
    let member = |session: &str, name: &str| Member {
        identity: id(session),
        name: name.into(),
        agent: None,
        role: "member".into(),
        entered: true,
    };
    RoomRead {
        events,
        members: vec![member("alf", "Alma"), member("mc", "Mae")],
        can_post: true,
        served: 0,
    }
}

fn posts(rows: &[(String, Row)]) -> Vec<&Post> {
    rows.iter()
        .filter_map(|(_, row)| {
            if let Row::Post(post) = row {
                Some(post.as_ref())
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn posts_close_together_by_one_author_share_a_header() {
    let rows = rows_of(
        &read(vec![
            post(1, NOON, "alf", "one", None),
            post(2, NOON + MINUTE, "alf", "two", None),
            // Past the gap, a new header.
            post(3, NOON + 20 * MINUTE, "alf", "three", None),
            post(4, NOON + 21 * MINUTE, "mc", "four", None),
        ]),
        NOON,
        &|_| None,
        crate::clock::Zone::Local,
    );
    let flags: Vec<(bool, bool)> = posts(&rows).iter().map(|p| (p.first, p.last)).collect();
    assert_eq!(
        flags,
        [(true, false), (false, true), (true, true), (true, true)]
    );
    // The room's history starts at 1, so there is nothing earlier.
    assert!(!rows.iter().any(|(_, row)| *row == Row::Earlier));
    assert!(matches!(&rows[0].1, Row::Day(day) if day == "Today"));
}

#[test]
fn the_persons_posts_are_theirs_and_names_come_off_the_front() {
    let rows = rows_of(
        &read(vec![
            post(5, NOON, "operator", "hello", None),
            post(6, NOON, "alf", "Alma \u{2192} done", None),
        ]),
        NOON,
        &|_| None,
        crate::clock::Zone::Local,
    );
    let held = posts(&rows);
    assert!(held[0].who.mine && held[0].who.name == "You");
    assert_eq!(held[1].text, "done");
    // History before 5 is not held.
    assert_eq!(rows[0].1, Row::Earlier);
}

#[test]
fn a_reply_quotes_only_a_post_further_up() {
    let rows = rows_of(
        &read(vec![
            post(1, NOON, "alf", "**Plan**: ship it", None),
            post(2, NOON, "mc", "agreed", Some(1)),
            post(3, NOON, "alf", "ok", Some(1)),
            post(4, NOON, "mc", "old", Some(99)),
        ]),
        NOON,
        &|_| None,
        crate::clock::Zone::Local,
    );
    let held = posts(&rows);
    assert_eq!(held[1].quote, None, "a reply to the post right above it");
    assert!(
        matches!(&held[2].quote, Some(Quote::Post { who, excerpt }) if who.name == "Alma" && excerpt == "Plan: ship it")
    );
    assert_eq!(held[3].quote, Some(Quote::Earlier));
}

#[test]
fn the_persons_first_opening_of_a_room_is_one_joined_line() {
    // As Prefrontal records it: the person's `joined`, then their `enter`.
    let rows = rows_of(
        &read(vec![
            event(1, NOON, "alf", Happening::Entered),
            event(2, NOON, "operator", Happening::Joined),
            event(3, NOON, "operator", Happening::Entered),
        ]),
        NOON,
        &|_| None,
        crate::clock::Zone::Local,
    );
    let lines: Vec<String> = rows
        .iter()
        .filter_map(|(_, row)| match row {
            Row::Events {
                kind,
                authors,
                targets,
                reasons,
            } => Some(system_line(kind, authors, targets, reasons)),
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["Alma and You joined"]);
}

#[test]
fn reactions_sit_on_their_post_and_events_merge() {
    let signal = |seq, author, target| {
        event(
            seq,
            NOON,
            author,
            Happening::Signal {
                kind: AGREE.into(),
                target,
                note: None,
            },
        )
    };
    let rows = rows_of(
        &read(vec![
            event(1, NOON, "alf", Happening::Entered),
            event(2, NOON, "mc", Happening::Entered),
            post(3, NOON, "alf", "plan", None),
            signal(4, "mc", Some(3)),
            signal(5, "operator", Some(3)),
            // On a post the room has not read.
            signal(6, "mc", Some(99)),
            post(7, NOON, "mc", "rollout", None),
            signal(8, "alf", Some(7)),
            // Naming no post: it answers the room, so it sits on none, not
            // even the newest one.
            signal(9, "alf", None),
        ]),
        NOON,
        &|_| None,
        crate::clock::Zone::Local,
    );
    assert!(
        rows.iter()
            .any(|(_, row)| matches!(row, Row::Events { kind, authors, .. }
        if kind == "enter" && authors == &["Alma".to_string(), "Mae".to_string()]))
    );
    let held = posts(&rows);
    let names = |post: &Post| -> Vec<(String, String)> {
        post.reactions
            .iter()
            .map(|reaction| (reaction.kind.clone(), reaction.caption()))
            .collect()
    };
    assert_eq!(names(held[0]), [(AGREE.to_string(), "Mae and You".into())]);
    assert_eq!(names(held[1]), [(AGREE.to_string(), "Alma".into())]);
    assert_eq!(
        (held[0].agreed, held[1].agreed),
        (true, false),
        "only the first post has the person's agreement"
    );
    let lines: Vec<&str> = rows
        .iter()
        .filter_map(|(_, row)| match row {
            Row::Reaction { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(lines, ["Mae agreed", "Alma agreed"]);
}

#[test]
fn the_composer_names_a_short_room() {
    assert_eq!(placeholder("#fleet-notices"), "Message #fleet-notices");
    assert_eq!(
        placeholder("Agent secrets: approved use without seeing them"),
        "Message the room"
    );
}

/// A post the rows hold is gone to; one older than the events held is
/// read first; a number naming an event or nothing goes nowhere.
#[test]
fn a_post_number_leads_to_its_row_or_to_reading_earlier_posts() {
    let mut held = read(vec![
        post(51, NOON, "alf", "A post", None),
        event(52, NOON, "mc", Happening::Joined),
        post(53, NOON, "mc", "Another", None),
    ]);
    let keys: Vec<String> = rows_of(&held, NOON, &|_| None, crate::clock::Zone::Local)
        .into_iter()
        .map(|(key, _)| key)
        .collect();
    let at = |seq| {
        keys.iter()
            .position(|k| *k == format!("post-{seq}"))
            .unwrap()
    };
    assert_eq!(seek(&keys, &held, 53), Seek::Row(at(53)));
    assert_eq!(seek(&keys, &held, 51), Seek::Row(at(51)));
    assert_eq!(seek(&keys, &held, 10), Seek::Older);
    assert_eq!(
        seek(&keys, &held, 52),
        Seek::Missing,
        "an event, not a post"
    );
    assert_eq!(seek(&keys, &held, 90), Seek::Missing);
    held.events.insert(0, post(1, NOON, "alf", "First", None));
    assert_eq!(
        seek(&keys, &held, 10),
        Seek::Missing,
        "the room's start is held"
    );
}

/// A screen reader hears each row of a room as who, when and the start of
/// what was said, also where the page shows the name and the time once for
/// several posts.
#[test]
fn a_posts_row_says_who_when_and_what() {
    let held = read(vec![
        post(1, NOON, "alf", "Plan: **ship it**\nToday.", None),
        post(2, NOON + 60_000, "alf", "Done.", None),
    ]);
    let rows = rows_of(&held, NOON, &|_| None, crate::clock::Zone::Utc);
    let spoken: Vec<String> = posts(&rows)
        .into_iter()
        .map(|post| post.spoken(crate::clock::Zone::Utc))
        .collect();
    let at = |ms| crate::model::clock(ms, crate::clock::Zone::Utc);
    assert_eq!(
        spoken,
        [
            format!("Alma, {}: Plan: ship it", at(NOON)),
            format!("Alma, {}: Done.", at(NOON + 60_000)),
        ]
    );
}
