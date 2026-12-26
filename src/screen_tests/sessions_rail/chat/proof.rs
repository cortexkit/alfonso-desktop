//! A session is read and written only while the list proves that the row it
//! was opened from names it, and nothing else on that computer does: a chat
//! is addressed by its harness and session id alone, so two programs that
//! each hold one of the same pair can't be told apart. These tests put a
//! second claim beside a shown session, take it away again, and change what
//! the row says.

use alfonso_core::views::{Component, Node};

use super::super::rect_of;
use super::*;
use crate::source::quick_sessions::chats;
use crate::source::quick_sessions::chats::send::SEND;
use crate::source::quick_sessions::chats::stop::STOP;
use crate::source::quick_sessions::look::UNAVAILABLE;
use crate::source::quick_sessions::tests::B;

const LAST_KNOWN: &str = crate::chat::quick::LAST_KNOWN;

/// The row of a session with the very pair of Studio's `qs_a`, under `id`:
/// the same program's when `runner` is none, else that program's.
pub(in super::super) fn rival(id: &str, runner: Option<&str>) -> Value {
    let mut row = row_of(Runner::ModelRunner.receipt(), A, "Studio", id);
    row["title"] = json!("The rival");
    if let Some(runner) = runner {
        row["runner"] = json!(runner);
    }
    row
}

fn proved(rig: &Rig) -> bool {
    chats::proved(&rig.rt.state, &visit(&rig.rt).shown)
}

/// Two rows claim one chat: window 1 shows the first, and window w2 opens
/// the second. Neither reads nor writes anything from then on; window 1
/// keeps its name for the session, marked as the last known, its last copy
/// and its words, and w2 has no name at all rather than the other's. A stop
/// held before that stops nothing, not even once the claim is settled and
/// the chat is read again.
#[test]
fn a_second_claim_on_a_shown_chat_ends_every_windows_reads_and_writes() {
    for runner in [None, Some("thalamus-harness")] {
        let Chat {
            mut rig, a, chat, ..
        } = opened(Runner::ModelRunner, Archive::ChatV2);
        let named = identity(&rig.rt);
        assert!(!named.contains(LAST_KNOWN), "{named}");
        running(&mut rig, &a, &chat, "run-quick");
        rig.until("Stop offered", |rig| element(&rig.rt, STOP).is_some());
        in_front(&mut rig.rt);
        settle_gate(&mut rig.rt);
        let [x, y, w, h] = rect_of(&rig.rt, STOP).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rig.rt.pointer_down(x, y);
        rig.frames(5);
        assert!(chats::stop::progress(&rig.rt.state, FIRST, &chat).is_some());

        also_listed(&mut rig, &a, 1, rival("qs_rival", runner));
        assert!(!proved(&rig), "{runner:?}");
        assert!(chats::stop::progress(&rig.rt.state, FIRST, &chat).is_none());
        assert!(element(&rig.rt, STOP).is_none(), "{runner:?}: Stop stayed");
        assert_eq!(identity(&rig.rt), format!("{named}{LAST_KNOWN}"));
        assert!(
            drawn_text(&rig.rt, Runner::ModelRunner.reply()),
            "the last copy"
        );
        a.take_captured();
        rig.rt.update(|s, _| {
            s.open_test_window("w2");
            let w2 = s.windows.id(Some("w2")).unwrap();
            assert!(area::open_chat(s, w2, &row_key(A, "qs_rival")));
        });
        type_words(&mut rig.rt, &chat, "kept");
        settle_gate(&mut rig.rt);
        click_key(&mut rig.rt, SEND);
        crate::screen_tests::physical_return(&mut rig.rt);
        rig.settle();
        let second = rig.rt.state.windows.get(Some("w2"));
        assert_eq!(
            second.quick_visit.as_ref().map(|visit| visit.known.clone()),
            Some(None),
            "{runner:?}: a name borrowed from another row"
        );
        assert!(second.quick_look.as_ref().is_some_and(|look| {
            !look.proved && look.chat.draft_only && look.chat.stop.control.is_none()
        }));
        assert_eq!(chat_requests(&a), Vec::<String>::new(), "{runner:?}");
        assert_eq!(box_words(&rig, &chat).as_deref(), Some("kept"));
        if runner.is_none() {
            rig.rt.pointer_up(x, y);
            continue;
        }

        // The other program's session is gone: a page names the first alone,
        // and its chat is read afresh. The pointer has been down on Stop all
        // along, and that press is over.
        queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
        a.script.set_rows(vec![row_of(
            Runner::ModelRunner.receipt(),
            A,
            "Studio",
            "qs_a",
        )]);
        a.notice(&json!({"version": 2, "changed": ["qs_a"], "deleted": ["qs_rival"]}));
        rig.until("the row proved again", proved);
        until_followed(&mut rig, &chat);
        assert_eq!(identity(&rig.rt), named);
        for _ in 0..50 {
            rig.rt.frame(0.05);
        }
        rig.rt.pointer_up(x, y);
        rig.settle();
        assert!(writes(&a).is_empty(), "an earlier press acted");
        assert_eq!(box_words(&rig, &chat).as_deref(), Some("kept"));
    }
}

/// A session opened from the second of two rows with one pair names no one:
/// nothing of it was ever proved, so the header says so, and offers nothing.
#[test]
fn a_session_never_proved_is_unavailable_and_borrows_no_name() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    also_listed(&mut rig, &a, 1, rival("qs_rival", Some("thalamus-harness")));
    a.take_captured();
    click_row(&mut rig.rt, A, "qs_rival");
    rig.settle();
    assert_eq!(identity(&rig.rt), UNAVAILABLE);
    let drawn = drawn_texts(&rig.rt);
    let in_pane = drawn.iter().filter(|words| *words == UNAVAILABLE).count();
    assert!(
        in_pane >= 2,
        "in the header and in place of the rows: {drawn:?}"
    );
    assert!(element(&rig.rt, "attach").is_none());
    assert_eq!(chat_requests(&a), Vec::<String>::new());
}

/// The programs that serve a chat by its pair, and two that don't: a
/// session of theirs is listed and opens, and nothing of it is read. The
/// same pair on another computer is a chat of its own.
#[test]
fn only_a_program_known_to_serve_the_pair_is_ever_asked() {
    for (runner, harness, served) in [
        ("broca", "broca", true),
        ("thalamus-harness", "pi", true),
        ("thalamus-harness", "claude-code", true),
        ("thalamus-pi", "pi", false),
        ("thalamus-harness", "codex", false),
    ] {
        let mut rig = connected((1280., 800.));
        let (a, b) = (rig.pair("fa", A), rig.pair("fb", B));
        let mut on_a = rival("qs_a", Some(runner));
        on_a["harness"] = json!(harness);
        let mut on_b = row_of(Runner::ModelRunner.receipt(), B, "Desk", "qs_b");
        on_b["harness"] = json!("broca");
        a.script.set_rows(vec![on_a]);
        b.script.set_rows(vec![on_b]);
        rig.until("both listed", |rig| {
            rig.rows(1, A) == ["qs_a"] && rig.rows(1, B) == ["qs_b"]
        });
        rig.ready_paired(A, &a);
        rig.ready_paired(B, &b);
        a.take_captured();
        b.take_captured();
        // A watch that nothing answers is asked for again after a pause, which can
        // pass at any point of this test.
        let page = recorded_page(Runner::ModelRunner, |_| {});
        a.script.queue_list(&page);
        a.script.serve_list();
        click_row(&mut rig.rt, A, "qs_a");
        rig.settle();
        let asked = std::cell::RefCell::new(chat_requests(&a));
        assert_eq!(!asked.borrow().is_empty(), served, "{runner}/{harness}");
        if served {
            // The last of its requests, which can still be on its way.
            rig.until("its watch", |_| {
                asked.borrow_mut().extend(chat_requests(&a));
                let asked = asked.borrow();
                asked.iter().any(|method| method == "session.chat_watch")
            });
        }
        assert!(chat_requests(&b).is_empty());
        chat_requests(&a);
        click_row(&mut rig.rt, B, "qs_b");
        rig.settle();
        assert!(!chat_requests(&b).is_empty(), "the other computer's chat");
        assert_eq!(
            chat_requests(&a),
            Vec::<String>::new(),
            "{runner}/{harness}"
        );
    }
}

/// While the session a window goes back to was away behind another, its row
/// stopped proving it: Back shows its last copy and its words under its last
/// known name, asks its computer for nothing, and Back still leads on.
#[test]
fn back_to_a_session_no_longer_proved_shows_what_was_held_and_asks_nothing() {
    let (mut rig, a) = listed(Runner::ModelRunner);
    also_listed(&mut rig, &a, 1, second_row());
    let first = open(&mut rig, &a, "qs_a");
    let named = identity(&rig.rt);
    type_words(&mut rig.rt, &first, "for later");
    let second = open(&mut rig, &a, "qs_b");
    also_listed(&mut rig, &a, 2, rival("qs_rival", Some("thalamus-harness")));
    assert!(proved(&rig), "the session shown is another chat");
    a.take_captured();
    back(&mut rig.rt);
    rig.settle();
    assert_eq!(shown(&rig).as_ref(), Some(&first));
    assert_eq!(identity(&rig.rt), format!("{named}{LAST_KNOWN}"));
    assert!(
        drawn_text(&rig.rt, Runner::ModelRunner.reply()),
        "the last copy"
    );
    assert_eq!(box_words(&rig, &first).as_deref(), Some("for later"));
    settle_gate(&mut rig.rt);
    return_in_box(&mut rig.rt, &first);
    rig.settle();
    assert_eq!(chat_requests(&a), Vec::<String>::new());
    assert_ne!(first, second);
    back(&mut rig.rt);
    assert_eq!(shown(&rig), None);
}

/// A new title reaches the header by itself, with nothing pressed.
#[test]
fn a_new_title_shows_in_the_header_as_the_list_learns_it() {
    let Chat { mut rig, a, .. } = opened(Runner::ModelRunner, Archive::ChatV1);
    let mut row = row_of(Runner::ModelRunner.receipt(), A, "Studio", "qs_a");
    row["title"] = json!("A better title");
    a.script.set_rows(vec![row]);
    a.notice(&json!({"version": 1, "changed": ["qs_a"]}));
    until_drawn(&mut rig, "A better title");
    assert!(identity(&rig.rt).starts_with("A better title \u{b7} Studio \u{b7} "));
}

/// With the messages, the keyboard and the clock left alone, the row's proof
/// goes and comes back, and then its title changes: each time the name in
/// the header, what is spoken and shown on hover, and whether the box may
/// send follow by themselves, and then the window asks for no other frame.
#[test]
fn proof_and_title_change_the_header_and_the_box_by_themselves_and_then_all_rests() {
    let Chat { mut rig, a, .. } = opened(Runner::ModelRunner, Archive::ChatV2);
    rig.rt.pointer_leave();
    rig.rt.update(|_, tx| tx.blur());
    let named = identity(&rig.rt);
    let now = |rig: &Rig| {
        let name = element(&rig.rt, crate::chat::quick::IDENTITY).unwrap();
        let help = name.help.unwrap().replace(['\u{2066}', '\u{2069}'], "");
        let send = element(&rig.rt, SEND).expect("Send");
        (help, !send.disabled)
    };
    rig.until("the box may send", |rig| now(rig).1);
    assert_eq!(now(&rig).0, named);

    also_listed(&mut rig, &a, 1, rival("qs_rival", Some("thalamus-harness")));
    let last_known = format!("{named}{LAST_KNOWN}");
    assert_eq!(identity(&rig.rt), last_known);
    assert_eq!(now(&rig), (last_known, false));
    rig.settle();
    draws_no_frame(&mut rig);

    let own = |title: Option<&str>| {
        let mut row = row_of(Runner::ModelRunner.receipt(), A, "Studio", "qs_a");
        if let Some(title) = title {
            row["title"] = json!(title);
        }
        row
    };
    // The chat asks what came since, and reads its newest page where the
    // recorded answer doesn't say.
    a.script
        .queue_altered(Archive::ChatV1, "model-runner-01-page", |_| {});
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    a.script.set_rows(vec![own(None)]);
    a.notice(&json!({"version": 2, "changed": ["qs_a"], "deleted": ["qs_rival"]}));
    rig.until("the box may send again", |rig| now(rig).1);
    assert_eq!(identity(&rig.rt), named);
    assert_eq!(now(&rig).0, named);

    a.script.set_rows(vec![own(Some("A better title"))]);
    a.notice(&json!({"version": 3, "changed": ["qs_a"]}));
    until_drawn(&mut rig, "A better title");
    assert!(identity(&rig.rt).starts_with("A better title \u{b7} Studio \u{b7} "));
    assert_eq!(now(&rig), (identity(&rig.rt), true));
    rig.settle();
    draws_no_frame(&mut rig);
}

/// The names of the session [`narrow`] draws.
const LONG_COMPUTER: &str = "The workshop computer under the stairs";
const LONG_TITLE: &str = "A long title that has far more words than such a header has room for";

/// A session of a long title on a computer of a long name, no longer proved,
/// in a pane 320 points wide, which is as narrow as a Chat gets; and the size
/// of its window.
pub(in super::super) fn narrow() -> (Rig, (u32, u32)) {
    narrow_beside(&[Component::Chat])
}

/// [`narrow`], where the pane switches between `tabs`, the Chat among them.
fn narrow_beside(tabs: &[Component]) -> (Rig, (u32, u32)) {
    let mut rig = connected((1280., 800.));
    let pane = if tabs.len() > 1 {
        super::readers::tabbed(40, tabs)
    } else {
        Node::pane(40, tabs[0])
    };
    super::readers::arrange(&mut rig, pane);
    let a = rig.pair("fa", A);
    let mut row = row_of(Runner::ModelRunner.receipt(), A, LONG_COMPUTER, "qs_a");
    row["title"] = json!(LONG_TITLE);
    a.script.set_rows(vec![row]);
    rig.until("the row listed", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.ready_paired(A, &a);
    open(&mut rig, &a, "qs_a");
    // The rail stays open, and the rest of the window is what the pane has.
    let rest = rect_of(&rig.rt, &sheet(&rig.rt)).unwrap();
    let size = (1280. - rest[2] + 320., 800.);
    rig.rt.set_viewport(size, 1.);
    rig.frames(4);
    let width = rect_of(&rig.rt, &sheet(&rig.rt)).unwrap()[2];
    assert!((width - 320.).abs() < 2., "{width}");
    let mut other = rival("qs_rival", Some("thalamus-harness"));
    other["computer"]["name"] = json!(LONG_COMPUTER);
    also_listed(&mut rig, &a, 1, other);
    (rig, (size.0 as u32, size.1 as u32))
}

/// The narrowest header, once the row proves nothing: the title gives way
/// whole before the computer's name does, and the words that say it is only
/// the last known never do. Its folder and persona are in its spoken name
/// and its help, it takes no Tab stop, and the actions stand last, disabled.
#[test]
fn a_narrow_header_keeps_the_words_that_say_it_is_only_the_last_known() {
    narrow_header(narrow().0, "CHAT", true);
    // Among tabs the one that shows keeps its whole name, and the tabs leave
    // no room for the computer's.
    let tabs = [Component::Chat, Component::ContextMap];
    narrow_header(narrow_beside(&tabs).0, "Chat", false);
}

/// The header of [`narrow_beside`]'s pane, headed `title_of_pane`, with room
/// left for some of the computer's name when `room_to_name`.
fn narrow_header(rig: Rig, title_of_pane: &str, room_to_name: bool) {
    let (title, computer) = (LONG_TITLE, LONG_COMPUTER);
    let part = |rig: &Rig, words: &str| {
        let sheet = rect_of(&rig.rt, &sheet(&rig.rt)).unwrap();
        rig.rt
            .elements()
            .into_iter()
            .filter(|e| !e.exiting && e.rect[0] >= sheet[0] && e.rect[1] < sheet[1] + 32.)
            .find(|e| {
                let text = e.text.as_deref().unwrap_or_default();
                text.replace(['\u{2066}', '\u{2069}'], "") == words
            })
            .unwrap_or_else(|| panic!("{words:?} not in the header"))
    };
    let (cut, named, last) = (
        part(&rig, title),
        part(&rig, computer),
        part(&rig, LAST_KNOWN),
    );
    let pane = part(&rig, title_of_pane);
    assert!(!pane.text_cut, "the pane's own title: {:?}", pane.rect);
    assert!(cut.rect[2] < 1., "the title still shows: {:?}", cut.rect);
    let shows = named.rect[2] > 1.;
    assert!(shows == room_to_name && named.text_cut, "{:?}", named.rect);
    assert!(!last.text_cut, "{:?}", last.rect);
    let sheet = rect_of(&rig.rt, &sheet(&rig.rt)).unwrap();
    let more = element(&rig.rt, crate::chat::quick::MORE).expect("the actions");
    assert!(last.rect[0] + last.rect[2] <= more.rect[0]);
    assert!(more.rect[0] + more.rect[2] <= sheet[0] + sheet[2]);
    assert!(!more.focusable);
    let name = element(&rig.rt, crate::chat::quick::IDENTITY).unwrap();
    assert!(!name.focusable, "a Tab stop of its own");
    assert_eq!(
        identity(&rig.rt),
        format!("{title} \u{b7} {computer} \u{b7} /Projects/Example \u{b7} Chat{LAST_KNOWN}")
    );
}
