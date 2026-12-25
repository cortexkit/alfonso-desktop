//! Quick sessions' chats in the real app: two paired computers each hold a
//! session with the same harness and session id, and an ordinary chat is
//! read by that same pair. Each is read over its own computer's recording
//! stand-in, into its own store, and saved and read back apart, and the
//! ordinary chat keeps its own store and its route.

use alfonso_core::wire::quick_chat::QuickChatKey;
use alfonso_core::wire::transcript::{Key, Part, Role, Transcript, Update, page};

use super::super::chats::{self, Chats, Settled, Step};
use super::super::recorders::{Archive, Kind, StandIn};
use super::*;
use crate::source::reach::reach_quick_chat;
use crate::state::FIRST;

/// The recorded newest page of a quick session, its reply saying `words`.
fn page_saying(words: &str) -> alfonso_core::wire::transcript::Page {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-quick-session-v1/model-runner-01-page.json");
    let mut frame: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let reply = &mut frame["result"]["messages"][1];
    assert_eq!(reply["role"], "assistant");
    reply["text"] = json!(words);
    reply["parts"][0]["text"] = json!(words);
    page(&serde_json::to_vec(&frame).unwrap()).unwrap()
}

/// What a chat's replies say.
fn said(transcript: Option<&Transcript>) -> Vec<String> {
    transcript
        .into_iter()
        .flat_map(|held| &held.messages)
        .filter(|message| message.role == Role::Assistant)
        .flat_map(|message| &message.parts)
        .filter_map(|part| match part {
            Part::Text(words) => Some(words.clone()),
            _ => None,
        })
        .collect()
}

/// The pair both computers' sessions and the ordinary chat share.
fn pair() -> Key {
    ("broca".into(), "quick-session-chat".into())
}

/// Two paired computers, Studio (A) and Desk (B), each listing its session
/// with the same harness and session id, both ready for quick-session
/// interactions only over their recording stand-ins. Window 1 shows the
/// Sessions list; window "w2" is open too.
fn two_owners() -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let mut rig = Rig::new();
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    b.script.set_rows(vec![row(B, "Desk", "qs_b")]);
    rig.show_sessions(1, true);
    rig.until("both computers' rows", |rig| {
        rig.rows(1, A) == ["qs_a"] && rig.rows(1, B) == ["qs_b"]
    });
    rig.rt.update(|s, _| {
        let host = &mut s.data.quick_sessions;
        assert!(host.register_recording(&key(A), StandIn::Paired(&a)));
        assert!(host.register_recording(&key(B), StandIn::Paired(&b)));
        s.open_test_window("w2");
    });
    (rig, a, b)
}

/// The chat row `id` of computer `owner` names, from the decoded row.
fn chat_of(rig: &Rig, owner: &str, id: &str) -> QuickChatKey {
    QuickChatKey::of_row(rig.host().engine().row(&row_key(owner, id)).unwrap())
}

/// The page reads `recorder` carried, as their parameters.
fn page_reads(recorder: &Recorder) -> Vec<Value> {
    recorder
        .take_captured()
        .into_iter()
        .filter(|got| got.kind == Kind::Call)
        .map(|got| serde_json::from_slice::<Value>(&got.body).unwrap())
        .filter(|body| body["method"] == "session.transcript_page")
        .map(|body| body["params"].clone())
        .collect()
}

#[test]
fn quick_chats_of_two_computers_with_one_pair_stay_apart() {
    let (mut rig, a, b) = two_owners();
    // An ordinary chat read by the same pair.
    rig.rt.update(|s, _| {
        ShownBy::quiet(&mut s.data.transcripts)
            .apply_test(&pair(), Update::Page(page_saying("ordinary chat")));
    });
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-01-page");
    b.script
        .queue_reply(Archive::ChatV1, "model-runner-01-page");
    let (mut one, mut two) = (None, None);
    rig.rt.update(|s, _| {
        one = chats::show(s, FIRST, &row_key(A, "qs_a"));
        let w2 = s.windows.id(Some("w2")).unwrap();
        two = chats::show(s, w2, &row_key(B, "qs_b"));
    });
    let (one, two) = (one.unwrap(), two.unwrap());
    assert_eq!((one.pair(), two.pair()), (pair(), pair()));
    assert_ne!(one, two);
    assert_eq!(one, chat_of(&rig, A, "qs_a"));

    rig.until("both chats read over their own links", |rig| {
        let chats = &rig.host().chats.transcripts;
        [&one, &two]
            .iter()
            .all(|chat| !said(chats.of(chat)).is_empty())
    });
    // Each was read over its own computer's link, by its harness and session.
    for recorder in [&a, &b] {
        let reads = page_reads(recorder);
        assert!(!reads.is_empty(), "a chat was not read over its own link");
        for params in reads {
            assert_eq!(
                (&params["harness"], &params["session"]),
                (&json!("broca"), &json!("quick-session-chat"))
            );
        }
    }
    let state = &rig.rt.state;
    assert_eq!(
        state.data.quick_sessions.chats.transcripts.keys().count(),
        2
    );
    assert_eq!(
        said(ShownBy::peek(&state.data.transcripts).of(&pair())),
        ["ordinary chat"],
        "a quick chat's page landed in the ordinary store"
    );
    // Readers that know a chat by its pair alone never see a quick chat.
    assert!(
        state
            .chats_in_sight()
            .iter()
            .all(|(subject, _)| !matches!(subject, crate::chat::subject::Subject::Quick(_)))
    );
    assert_eq!(state.quick_chats_in_sight().len(), 2);
    // Their message boxes are keyed apart from each other and from any
    // Alfonso's.
    let boxes: std::collections::BTreeSet<String> = [
        crate::chat::chat_ref::ChatRef::Quick(&one),
        crate::chat::chat_ref::ChatRef::Quick(&two),
        crate::chat::chat_ref::ChatRef::Agent("broca"),
    ]
    .into_iter()
    .map(|chat| crate::chat::composer::chat_words_key(7, chat))
    .collect();
    assert_eq!(boxes.len(), 3);

    // Each window's words for each chat are its own.
    let mut w2 = None;
    rig.rt.update(|s, _| {
        w2 = Some(s.windows.number(s.windows.id(Some("w2")).unwrap()));
        chats::field(s, FIRST, &one, None).insert("to Studio");
        chats::keep(s, FIRST, &one);
        let id = s.windows.id(Some("w2")).unwrap();
        chats::field(s, id, &two, None).insert("to Desk");
        chats::keep(s, id, &two);
    });
    let w2 = w2.unwrap();
    let words = |chats: &Chats, window: u64, chat: &QuickChatKey| {
        chats
            .draft(window, chat)
            .map(|draft| draft.words.after.text.clone())
    };
    let chats = &rig.host().chats;
    assert_eq!(words(chats, 1, &one).as_deref(), Some("to Studio"));
    assert_eq!(words(chats, w2, &two).as_deref(), Some("to Desk"));
    assert_eq!(words(chats, 1, &two), None);
    assert_eq!(words(chats, w2, &one), None);

    // A message pressed for in each, and an answer for one: the other's
    // words and its pending message stay. Neither chat's words go over the
    // other computer's link.
    rig.rt.update(|s, _| {
        let route_one = s.data.quick_sessions.chats.held_route(&one).unwrap();
        let route_two = s.data.quick_sessions.chats.held_route(&two).unwrap();
        assert!(!route_one.same_route(&route_two));
        let (from_one, from_two) = {
            let chats = &s.data.quick_sessions.chats;
            (chats.revision(1, &one), chats.revision(w2, &two))
        };
        assert!(
            chats::begin_send(s, &from_one, &route_two).is_none(),
            "Studio's words went to Desk's link"
        );
        let first = chats::begin_send(s, &from_one, &route_one).unwrap();
        let second = chats::begin_send(s, &from_two, &route_two).unwrap();
        assert_ne!(first, second);
        assert!(
            chats::begin_send(s, &from_one, &route_one).is_none(),
            "one press sent twice"
        );
        let chats = &mut s.data.quick_sessions.chats;
        assert!(chats.answered(&first, true));
        assert!(!chats.answered(&first, true), "a late answer landed twice");
        assert_eq!(words(chats, 1, &one).as_deref(), Some(""));
        assert_eq!(words(chats, w2, &two).as_deref(), Some("to Desk"));
        assert_eq!(chats.pending(&two).count(), 1);
        assert_eq!(chats.pending(&one).count(), 0);
        assert_eq!(chats.take_settled(), [Settled::Sent(first)]);
    });
}

/// The chats are saved and the app starts again: each comes back apart,
/// with no words or pressed message, and is read again only over its
/// owner's link as it stands now. Deleting one session deletes only its
/// chat's saved copy.
#[test]
fn quick_chats_of_two_computers_stay_apart_after_a_restart() {
    let (mut rig, a, _b) = two_owners();
    let one = chat_of(&rig, A, "qs_a");
    let two = chat_of(&rig, B, "qs_b");
    rig.rt.update(|s, _| {
        let quick = &mut s.data.quick_sessions.chats.transcripts;
        // Each chat is held, as a window's follow would hold it.
        assert_eq!(quick.acquire(&one, false), None);
        assert_eq!(quick.acquire(&two, false), None);
        quick.update(&one, |store, pair| {
            store.apply_test(pair, Update::Page(page_saying("from Studio")))
        });
        quick.update(&two, |store, pair| {
            store.apply_test(pair, Update::Page(page_saying("from Desk")))
        });
        ShownBy::quiet(&mut s.data.transcripts)
            .apply_test(&pair(), Update::Page(page_saying("ordinary chat")));
        chats::field(s, FIRST, &one, None).insert("unsent");
        chats::keep(s, FIRST, &one);
        chats::save(s);
    });

    // The app starts again.
    rig.rt.update(|s, _| {
        s.data.quick_sessions.chats = Chats::default();
        chats::restore(s);
    });
    let state = &rig.rt.state;
    let quick = &state.data.quick_sessions.chats;
    assert_eq!(said(quick.transcripts.of(&one)), ["from Studio"]);
    assert_eq!(said(quick.transcripts.of(&two)), ["from Desk"]);
    assert_eq!(
        said(ShownBy::peek(&state.data.transcripts).of(&pair())),
        ["ordinary chat"]
    );
    assert!(
        quick.draft(1, &one).is_none(),
        "words came back after a restart"
    );
    assert_eq!(quick.pending(&one).count(), 0);
    assert!(
        quick.transcripts.held().is_empty(),
        "a restored chat is read"
    );

    // Desk's computer is paired again over a new link: its chat is reached
    // over that link only.
    let replaced = Recorder::new();
    replaced.script.set_rows(vec![row(B, "Desk", "qs_b")]);
    rig.link("fb", Some(&replaced));
    let mut registered = false;
    for _ in 0..200 {
        rig.frames(1);
        rig.rt.update(|s, _| {
            registered = s
                .data
                .quick_sessions
                .register_recording(&key(B), StandIn::Paired(&replaced));
        });
        if registered {
            break;
        }
    }
    assert!(registered, "Desk's new link was never bound");
    let route = reach_quick_chat(&rig.rt.state, &two).expect("Desk's chat is reachable");
    assert!(matches!(&route.conn, Conn::Paired { link, .. }
        if Arc::ptr_eq(link, &replaced.link())));

    // Studio's session is deleted: only its chat's saved copy goes. The
    // Sessions list is shown again first, as after a real start, so it
    // lists Studio's row again.
    rig.show_sessions(1, false);
    rig.settle();
    rig.show_sessions(1, true);
    rig.until("Studio's row listed again", |rig| {
        rig.rows(1, A) == ["qs_a"]
    });
    a.notice(&json!({ "version": 1, "deleted": ["qs_a"] }));
    rig.until("Studio's row retired", |rig| rig.rows(1, A).is_empty());
    rig.settle();
    rig.rt.update(|s, _| {
        s.data.quick_sessions.chats = Chats::default();
        chats::restore(s);
    });
    let quick = &rig.rt.state.data.quick_sessions.chats;
    assert!(
        quick.transcripts.of(&one).is_none(),
        "a deleted chat came back"
    );
    assert_eq!(said(quick.transcripts.of(&two)), ["from Desk"]);
    assert_eq!(
        said(ShownBy::peek(&rig.rt.state.data.transcripts).of(&pair())),
        ["ordinary chat"]
    );
}

/// A quick chat is read only over its owner's link while that owner is
/// ready for quick-session interactions. Without that it is away: nothing
/// is read anywhere, this computer's own connection included, and the
/// window keeps its words. A message pressed for over a link since replaced
/// is never sent again: one none of whose steps went out is not sent, one
/// that went out may have arrived.
#[test]
fn a_quick_chat_without_its_owners_link_is_away() {
    let mut rig = Rig::with_service();
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.show_sessions(1, true);
    rig.until("Studio's row", |rig| rig.rows(1, A) == ["qs_a"]);
    let one = chat_of(&rig, A, "qs_a");
    rig.rt.update(|s, _| {
        chats::show(s, FIRST, &row_key(A, "qs_a")).unwrap();
    });
    rig.settle();
    // Not registered with a recording stand-in, so not ready: away.
    assert!(reach_quick_chat(&rig.rt.state, &one).is_none());
    assert!(
        page_reads(&a).is_empty(),
        "an unready owner's chat was read"
    );
    assert!(
        !rig.service()
            .received()
            .iter()
            .any(|got| got.op == "session.transcript_page"),
        "a quick chat was read over this computer's own connection"
    );
    assert!(
        rig.host().chats.held_route(&one).is_none(),
        "an unready chat is followed"
    );

    rig.rt.update(|s, _| {
        assert!(
            s.data
                .quick_sessions
                .register_recording(&key(A), StandIn::Paired(&a))
        );
    });
    rig.until("Studio's chat followed", |rig| {
        rig.host().chats.held_route(&one).is_some()
    });
    let mut pressed = None;
    rig.rt.update(|s, _| {
        chats::field(s, FIRST, &one, None).insert("hello");
        chats::keep(s, FIRST, &one);
        let route = s.data.quick_sessions.chats.held_route(&one).unwrap();
        let from = s.data.quick_sessions.chats.revision(1, &one);
        let first = chats::begin_send(s, &from, &route).unwrap();
        chats::field(s, FIRST, &one, None).insert(" again");
        chats::keep(s, FIRST, &one);
        let from = s.data.quick_sessions.chats.revision(1, &one);
        let second = chats::begin_send(s, &from, &route).unwrap();
        assert!(
            chats::dispatch_step(s, &second, &Step::Send)
                .is_some_and(|(over, _)| over.same_route(&route))
        );
        pressed = Some((first, second));
    });
    let (first, second) = pressed.unwrap();

    // The link is replaced: the chat is away until it is ready again.
    let replaced = Recorder::new();
    replaced.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.link("fa", Some(&replaced));
    rig.until("Studio's chat away", |rig| {
        rig.host().chats.held_route(&one).is_none()
    });
    let mut settled = Vec::new();
    rig.rt.update(|s, _| {
        settled = s.data.quick_sessions.chats.take_settled();
        assert!(
            chats::dispatch_step(s, &first, &Step::Send).is_none(),
            "a step may go out unpressed"
        );
        assert!(chats::dispatch_step(s, &second, &Step::Send).is_none());
        assert_eq!(
            s.data
                .quick_sessions
                .chats
                .draft(1, &one)
                .map(|draft| draft.words.after.text.as_str()),
            Some("hello again"),
            "the words left the box"
        );
    });
    settled.sort_by_key(|settled| format!("{settled:?}"));
    assert_eq!(
        settled,
        [Settled::NotSent(first), Settled::PossiblyReceived(second)]
    );
    assert!(
        page_reads(&replaced).is_empty(),
        "read over an unregistered link"
    );
}

/// An ordinary chat no Alfonso owns is still read from this computer, as
/// before quick sessions, while a quick chat with the same pair is shown
/// and read over its owner's link; nothing attributes that pair to anyone.
#[test]
fn an_ordinary_chats_route_is_unchanged_by_a_quick_chat_with_its_pair() {
    let (mut rig, a, _b) = two_owners();
    let here = Recorder::new();
    rig.rt.update(|s, _| {
        s.live.as_ref().unwrap().stand_in_here(here.conn("here"));
        chats::show(s, FIRST, &row_key(A, "qs_a")).unwrap();
    });
    a.script
        .queue_reply(Archive::ChatV1, "model-runner-01-page");
    let one = chat_of(&rig, A, "qs_a");
    rig.until("Studio's chat read", |rig| {
        rig.host().chats.held_route(&one).is_some()
    });
    let mut reached = None;
    rig.rt.update(|s, _| {
        let live = s.live.as_ref().unwrap();
        assert_eq!(s.data.chat_agent(&pair()), None);
        reached = Some(live.reach_chat(&mut s.data, &pair()));
    });
    let reached = reached.unwrap().expect("an ordinary chat is reached");
    assert_eq!(reached.agent(), None);
    assert!(matches!(&reached.conn, Conn::Paired { fingerprint, .. } if fingerprint == "here"));
}

/// A message pressed for in Studio's chat never starts or starts again over
/// Desk's link. Once the last window showing Studio's chat lets it go and
/// Studio's computer is paired again, a message none of whose steps went out
/// is not sent and one that went out may have arrived: no step of either goes
/// out over either link, and the words stay. Only a new press over Studio's
/// new link sends the unsent one again, as the same message.
#[test]
fn a_quick_message_goes_only_over_its_own_owners_current_link() {
    let (mut rig, _a, _b) = two_owners();
    let one = chat_of(&rig, A, "qs_a");
    let two = chat_of(&rig, B, "qs_b");
    rig.rt.update(|s, _| {
        chats::show(s, FIRST, &row_key(A, "qs_a")).unwrap();
        let w2 = s.windows.id(Some("w2")).unwrap();
        chats::show(s, w2, &row_key(B, "qs_b")).unwrap();
    });
    rig.until("both chats followed", |rig| {
        let chats = &rig.host().chats;
        chats.held_route(&one).is_some() && chats.held_route(&two).is_some()
    });
    let mut pressed = None;
    rig.rt.update(|s, _| {
        let studio = s.data.quick_sessions.chats.held_route(&one).unwrap();
        let desk = s.data.quick_sessions.chats.held_route(&two).unwrap();
        chats::field(s, FIRST, &one, None).insert("hello");
        chats::keep(s, FIRST, &one);
        let from = s.data.quick_sessions.chats.revision(1, &one);
        assert!(
            chats::begin_send(s, &from, &desk).is_none(),
            "Studio's words were pressed for over Desk's link"
        );
        let first = chats::begin_send(s, &from, &studio).unwrap();
        chats::field(s, FIRST, &one, None).insert(" again");
        chats::keep(s, FIRST, &one);
        let from = s.data.quick_sessions.chats.revision(1, &one);
        let second = chats::begin_send(s, &from, &studio).unwrap();
        assert!(chats::dispatch_step(s, &second, &Step::Send).is_some());
        pressed = Some((first, second, studio, desk));
    });
    let (first, second, studio, desk) = pressed.unwrap();

    // The last window showing Studio's chat lets it go, then Studio's
    // computer is paired again over a new link.
    rig.rt.update(|s, _| chats::hide(s, FIRST));
    rig.until("Studio's chat let go", |rig| {
        rig.host().chats.held_route(&one).is_none()
    });
    let paired_again = Recorder::new();
    paired_again.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.link("fa", Some(&paired_again));
    rig.until("both of Studio's messages settled", |rig| {
        rig.host().chats.pending(&one).count() == 1
    });
    let mut settled = Vec::new();
    rig.rt.update(|s, _| {
        settled = s.data.quick_sessions.chats.take_settled();
        assert!(
            chats::dispatch_step(s, &first, &Step::Send).is_none(),
            "a step of an unsent message went out"
        );
        assert!(
            chats::dispatch_step(s, &second, &Step::Send).is_none(),
            "a step went out again"
        );
        assert!(
            chats::retry(s, &first, &desk).is_none(),
            "retried over Desk's link"
        );
        assert!(
            chats::retry(s, &first, &studio).is_none(),
            "retried over a replaced link"
        );
        assert_eq!(
            s.data
                .quick_sessions
                .chats
                .draft(1, &one)
                .map(|draft| draft.words.after.text.as_str()),
            Some("hello again"),
            "the words left the box"
        );
    });
    settled.sort_by_key(|settled| format!("{settled:?}"));
    assert_eq!(
        settled,
        [
            Settled::NotSent(first.clone()),
            Settled::PossiblyReceived(second)
        ]
    );
    assert!(
        page_reads(&paired_again).is_empty(),
        "a hidden chat was read"
    );

    // Studio's computer is ready over its new link: a new press sends the
    // unsent message again there, with the original message number.
    let mut registered = false;
    for _ in 0..200 {
        rig.frames(1);
        rig.rt.update(|s, _| {
            registered = s
                .data
                .quick_sessions
                .register_recording(&key(A), StandIn::Paired(&paired_again));
        });
        if registered {
            break;
        }
    }
    assert!(registered, "Studio's new link was never bound");
    rig.rt.update(|s, _| {
        let now = reach_quick_chat(s, &one).expect("Studio's chat is reachable");
        assert!(
            chats::retry(s, &first, &now).is_none(),
            "sent from a window that doesn't show the chat"
        );
        chats::show(s, FIRST, &row_key(A, "qs_a")).unwrap();
    });
    until_proved(&mut rig, &one);
    rig.rt.update(|s, _| {
        let now = reach_quick_chat(s, &one).expect("Studio's chat is reachable");
        assert!(!now.same_route(&studio));
        let next = chats::retry(s, &first, &now).unwrap();
        assert_eq!(next.number(), first.number());
        assert_ne!(next, first);
        assert!(chats::dispatch_step(s, &first, &Step::Send).is_none());
        assert!(
            chats::dispatch_step(s, &next, &Step::Send)
                .is_some_and(|(over, _)| over.same_route(&now))
        );
    });
}

/// Pairs Studio's computer again over a new recording link, listing its
/// row, and registers that link once the Sessions list has bound it.
fn pair_studio_again(rig: &mut Rig) -> Arc<Recorder> {
    let paired_again = Recorder::new();
    paired_again.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.link("fa", Some(&paired_again));
    let mut registered = false;
    for _ in 0..200 {
        rig.frames(1);
        rig.rt.update(|s, _| {
            registered = s
                .data
                .quick_sessions
                .register_recording(&key(A), StandIn::Paired(&paired_again))
        });
        if registered {
            break;
        }
    }
    assert!(registered, "Studio's new link was never bound");
    let studio = chat_of(rig, A, "qs_a");
    until_proved(rig, &studio);
    paired_again
}

/// Waits until Studio's list names its row's chat over the link it has now:
/// nothing is sent to a chat before that.
fn until_proved(rig: &mut Rig, chat: &QuickChatKey) {
    rig.until("Studio's row proved", |rig| {
        rig.host().engine().proves(&row_key(A, "qs_a"), chat)
    });
}

/// Studio's link changes while two messages are pressed for in its chat:
/// one from window 1, none of whose steps went out, and one from window w2,
/// a step of which was on its way. The first is never sent and keeps its
/// one attempt: a new press of the same words is refused, and only a
/// retry of that attempt over the new link sends them, once. The second
/// may have arrived and can't be sent again. Words a window changed since
/// are a new message of their own.
#[test]
fn one_revision_cannot_reopen_after_its_own_later_success() {
    let (mut rig, _a, _b) = two_owners();
    let one = chat_of(&rig, A, "qs_a");
    rig.rt.update(|s, _| {
        chats::show(s, FIRST, &row_key(A, "qs_a")).unwrap();
        let w2 = s.windows.id(Some("w2")).unwrap();
        chats::show(s, w2, &row_key(A, "qs_a")).unwrap();
    });
    rig.until("chat followed", |rig| {
        rig.host().chats.held_route(&one).is_some()
    });
    let mut data = None;
    rig.rt.update(|s, _| {
        let route = reach_quick_chat(s, &one).unwrap();
        chats::field(s, FIRST, &one, None).insert("first draft");
        chats::keep(s, FIRST, &one);
        let from = s.data.quick_sessions.chats.revision(1, &one);
        let first = chats::begin_send(s, &from, &route).unwrap();
        let w2 = s.windows.id(Some("w2")).unwrap();
        chats::field(s, w2, &one, None).insert("from the other window");
        chats::keep(s, w2, &one);
        let other = s
            .data
            .quick_sessions
            .chats
            .revision(s.windows.number(w2), &one);
        let in_flight = chats::begin_send(s, &other, &route).unwrap();
        assert!(chats::dispatch_step(s, &in_flight, &Step::Send).is_some());
        data = Some((first, from, in_flight, w2));
    });
    let (first, from, in_flight, w2) = data.unwrap();
    pair_studio_again(&mut rig);
    rig.rt.update(|s, _| {
        let route = reach_quick_chat(s, &one).unwrap();
        let mut settled = s.data.quick_sessions.chats.take_settled();
        settled.sort_by_key(|settled| format!("{settled:?}"));
        assert_eq!(
            settled,
            [
                Settled::NotSent(first.clone()),
                Settled::PossiblyReceived(in_flight.clone())
            ]
        );
        assert!(
            chats::begin_send(s, &from, &route).is_none(),
            "unchanged words got a second attempt"
        );
        assert!(
            chats::retry(s, &in_flight, &route).is_none(),
            "a step on its way before the link changed was sent again"
        );
        assert!(chats::dispatch_step(s, &in_flight, &Step::Send).is_none());

        // Changed words in the other window are a message of their own.
        chats::field(s, w2, &one, None).insert(" again");
        chats::keep(s, w2, &one);
        let changed = s
            .data
            .quick_sessions
            .chats
            .revision(s.windows.number(w2), &one);
        assert!(chats::begin_send(s, &changed, &route).is_some());

        // A new press sends the unsent words again, not a second message.
        let next = chats::retry(s, &first, &route).unwrap();
        assert_eq!(next.number(), first.number());
        assert!(chats::begin_send(s, &from, &route).is_none());
        assert!(
            chats::dispatch_step(s, &next, &Step::Send)
                .is_some_and(|(over, _)| over.same_route(&route))
        );
        assert!(s.data.quick_sessions.chats.answered(&next, true));
        assert_eq!(
            s.data
                .quick_sessions
                .chats
                .draft(1, &one)
                .map(|draft| draft.words.after.text.as_str()),
            Some("")
        );
        assert!(
            chats::retry(s, &first, &route).is_none() && chats::retry(s, &next, &route).is_none(),
            "the original retry could send the already accepted draft again"
        );
        assert!(chats::begin_send(s, &from, &route).is_none());
        assert_eq!(
            s.data.quick_sessions.chats.take_settled(),
            [Settled::Sent(next)]
        );
    });
}

/// No request leaves the recorder. These controls check what a future
/// message box may hand off after a change of draft or connection.
fn reviewed_draft() -> (Rig, Arc<Recorder>, Arc<Recorder>, QuickChatKey) {
    let (mut rig, a, b) = two_owners();
    let one = chat_of(&rig, A, "qs_a");
    rig.rt.update(|s, _| {
        chats::show(s, FIRST, &row_key(A, "qs_a")).unwrap();
        chats::field(s, FIRST, &one, None).insert("first draft");
        chats::keep(s, FIRST, &one);
    });
    rig.until("chat followed", |rig| {
        rig.host().chats.held_route(&one).is_some()
    });
    (rig, a, b, one)
}

#[test]
fn continuation_check_held_send_never_takes_the_new_draft() {
    let (mut rig, _a, _b, one) = reviewed_draft();
    rig.rt.update(|s, _| {
        let drawn = chats::at(s, FIRST, &one);
        let (old, _) = chats::review(s, FIRST, &drawn).unwrap();
        let second = s.windows.id(Some("w2")).unwrap();
        chats::field(s, second, &one, None).insert("different window");
        chats::keep(s, second, &one);
        assert_eq!(
            s.data
                .quick_sessions
                .chats
                .revision(s.windows.number(second), &one)
                .revision,
            old.revision
        );
        assert!(
            chats::review(s, second, &drawn).is_none(),
            "same revision in another window"
        );
        chats::field(s, FIRST, &one, None).insert(" changed");
        chats::keep(s, FIRST, &one);
        let fresh = chats::at(s, FIRST, &one);
        let (now, _) = chats::review(s, FIRST, &fresh).unwrap();
        assert_ne!(old, now);
        assert!(
            chats::review(s, FIRST, &drawn).is_none(),
            "old review took the changed words"
        );
    });
}

#[test]
fn continuation_check_captured_revision_never_becomes_a_new_message() {
    let (mut rig, _a, _b, one) = reviewed_draft();
    let mut pressed = None;
    rig.rt.update(|s, _| {
        let (from, route) = chats::review(s, FIRST, &chats::at(s, FIRST, &one)).unwrap();
        let sent = chats::begin_send(s, &from, &route).unwrap();
        assert!(chats::dispatch_step(s, &sent, &Step::Send).is_some());
        pressed = Some((sent, from));
    });
    let (sent, from) = pressed.unwrap();
    let _next = pair_studio_again(&mut rig);
    rig.rt.update(|s, _| {
        let route = reach_quick_chat(s, &one).unwrap();
        assert_eq!(
            s.data.quick_sessions.chats.take_settled(),
            [Settled::PossiblyReceived(sent.clone())]
        );
        assert!(chats::retry(s, &sent, &route).is_none());
        assert!(
            chats::begin_send(s, &from, &route).is_none(),
            "possibly received revision got fresh IDs"
        );
        chats::field(s, FIRST, &one, None).insert(" changed");
        chats::keep(s, FIRST, &one);
        let (now, _) = chats::review(s, FIRST, &chats::at(s, FIRST, &one)).unwrap();
        assert_ne!(now, from);
        assert!(chats::begin_send(s, &now, &route).is_some());
    });
}

#[test]
fn continuation_check_old_reply_cannot_clear_a_retry() {
    let (mut rig, _a, _b, one) = reviewed_draft();
    let mut pressed = None;
    rig.rt.update(|s, _| {
        let (from, route) = chats::review(s, FIRST, &chats::at(s, FIRST, &one)).unwrap();
        pressed = chats::begin_send(s, &from, &route);
    });
    let old = pressed.unwrap();
    let _next = pair_studio_again(&mut rig);
    rig.rt.update(|s, _| {
        let route = reach_quick_chat(s, &one).unwrap();
        assert_eq!(
            s.data.quick_sessions.chats.take_settled(),
            [Settled::NotSent(old.clone())]
        );
        let fresh = chats::retry(s, &old, &route).unwrap();
        assert!(
            !s.data.quick_sessions.chats.answered(&old, false),
            "old continuation retired the fresh press"
        );
        assert_eq!(s.data.quick_sessions.chats.pending(&one).count(), 1);
        assert!(chats::dispatch_step(s, &old, &Step::Send).is_none());
        assert!(
            chats::dispatch_step(s, &fresh, &Step::Send)
                .is_some_and(|(actual, _)| actual.same_route(&route))
        );
        assert!(!s.data.quick_sessions.chats.answered(&old, true));
        assert!(s.data.quick_sessions.chats.answered(&fresh, true));
        assert_eq!(
            s.data.quick_sessions.chats.take_settled(),
            [Settled::Sent(fresh)]
        );
    });
}
