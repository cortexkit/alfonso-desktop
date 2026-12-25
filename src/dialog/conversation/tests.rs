use alfonso_core::gate::Gate;
use alfonso_core::panes::conversation::Read;
use alfonso_core::wire::peers::{Failure, Page, Refusal, Urgency};
use rune::{Env, Key, KeyEvent, Mods, Runtime};

use super::scenes::{FALLBACK, OTHER, OWN, TARGET, message};
use super::*;
use crate::screen_tests::{click, rect_of, window_of};
use crate::source::conversation_reads::TestReads;

fn window() -> Runtime<App> {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.conversation_reads = Some(TestReads::default());
    });
    rt
}

fn launch(rt: &mut Runtime<App>, at: &'static str) {
    rt.update(move |s, tx| open(s, OTHER, OWN, Some(at), None, Some(FALLBACK), tx));
}

fn press(rt: &mut Runtime<App>, key: Key, mods: Mods) {
    rt.key(KeyEvent { key, mods });
    rt.frame(0.);
}

fn letter(rt: &mut Runtime<App>, words: &str) {
    press(rt, Key::Text(words.into()), Mods::default());
}

fn wait_for(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..40 {
        if ready(rt) {
            return;
        }
        rt.frame(0.);
    }
    assert!(ready(rt), "dialog did not reach {what}");
}

fn reads(rt: &Runtime<App>) -> &[(String, String, Read)] {
    &rt.state.conversation_reads.as_ref().unwrap().calls
}

fn send(rt: &mut Runtime<App>, answer: Result<Page, Failure>) {
    wait_for(rt, "a request to answer", |rt| {
        !rt.state
            .conversation_reads
            .as_ref()
            .unwrap()
            .replies
            .is_empty()
    });
    rt.state
        .conversation_reads
        .as_mut()
        .unwrap()
        .replies
        .pop_front()
        .unwrap()
        .send(answer)
        .unwrap();
}

fn page(rt: &mut Runtime<App>, number: i64, cursor: Option<&str>) -> Page {
    let now = rt.state.model.now;
    let messages = (0..50)
        .map(|i| {
            let n = number * 50 + i;
            let id = format!("note-{n}");
            message(
                &id,
                if n % 2 == 0 { OWN } else { OTHER },
                &format!("Words for message {n}."),
                now - n * 60_000,
                None,
            )
        })
        .collect();
    Page {
        messages,
        next: cursor.map(str::to_owned),
        newer: None,
    }
}

fn here(rt: &Runtime<App>, key: &str) -> bool {
    let Some([_, y, _, h]) = rect_of(rt, key) else {
        return false;
    };
    let Some([_, top, _, height]) = rect_of(rt, VIEWPORT) else {
        return false;
    };
    y + h > top && y < top + height
}

fn ringed(rt: &Runtime<App>, id: &str) -> bool {
    active(&rt.state, crate::state::FIRST).is_some_and(|o| o.thread.selected() == Some(id))
        && here(rt, id)
        && here(rt, "conversation-ring")
}

fn text_is_drawn(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(words) && !e.exiting)
}

#[test]
fn newest_bubble_leaves_room_above_the_shortcuts() {
    let mut rt = window();
    launch(&mut rt, "note-0");
    let result = page(&mut rt, 0, Some("older"));
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the newest message", |rt| ringed(rt, "note-0"));
    let [_, foot, ..] = rect_of(&rt, crate::dialog::FOOT).unwrap();
    let [_, y, _, h] = rect_of(&rt, "conversation-ring").unwrap();
    let gap = foot - y - h;
    assert!(
        (gap - 12.).abs() <= 1.,
        "gap above the shortcuts: {gap} points"
    );
    let [_, before, _, height] = rect_of(&rt, "note-1").unwrap();
    assert!(
        (y - before - height - 4.).abs() <= 1.,
        "the inset above the last bubble changed"
    );
    assert_eq!(reads(&rt).len(), 1);
}

#[test]
fn conversation_opens_at_the_ring_with_one_read_and_stays_quiet() {
    let mut rt = window();
    launch(&mut rt, "note-36");
    wait_for(&mut rt, "Reading in the dialog", |rt| {
        text_is_drawn(rt, "Reading…")
    });
    let mut result = page(&mut rt, 0, Some("older"));
    result.newer = Some("later".into());
    result.messages[36].urgency = Urgency::High;
    result.messages[37].urgency = Urgency::Unknown;
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the first-page ring in sight", |rt| {
        ringed(rt, "note-36")
    });
    assert_eq!(
        reads(&rt),
        [(OTHER.into(), OWN.into(), Read::Around("note-36".into()))],
        "opening around the card must make exactly one read"
    );
    assert!(here(&rt, "conversation-urgency"));
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some("conversation-urgency"))
            .count(),
        1,
        "only the high-urgency message gets a chip"
    );
    let version = Shown::version(&active(&rt.state, crate::state::FIRST).unwrap().thread);
    for _ in 0..20 {
        rt.frame(0.);
    }
    assert_eq!(
        reads(&rt).len(),
        1,
        "settled frames must not start more reads"
    );
    assert_eq!(
        Shown::version(&active(&rt.state, crate::state::FIRST).unwrap().thread),
        version,
        "settled frames must leave the reader kept"
    );
}

// A message the chat's own Alfonso sent opens the same window, at that
// message, found by its words in the one read the dialog makes anyway.
#[test]
fn a_sent_message_opens_the_conversation_ringed_on_it_with_one_read() {
    let mut rt = window();
    rt.update(|s, tx| open_sent(s, OTHER, OWN, None, "Words for message 12.", tx));
    let result = page(&mut rt, 0, Some("older"));
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the sent message ringed in sight", |rt| {
        ringed(rt, "note-12")
    });
    assert_eq!(reads(&rt), [(OTHER.into(), OWN.into(), Read::Newest)]);
    // Stepping back and forward in the window's history opens it the same.
    let opening = active(&rt.state, crate::state::FIRST)
        .unwrap()
        .opening
        .clone();
    assert!(opening.sent);
    rt.update(move |s, tx| reopen(s, &opening, tx));
    let result = page(&mut rt, 0, Some("older"));
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the sent message ringed again", |rt| {
        ringed(rt, "note-12")
    });
}

#[test]
fn conversation_refresh_reads_one_later_page_then_one_newest_page() {
    let mut rt = window();
    launch(&mut rt, "note-36");
    let mut result = page(&mut rt, 0, Some("older"));
    result.newer = Some("later".into());
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the first-page ring in sight", |rt| {
        ringed(rt, "note-36")
    });
    let position = rect_of(&rt, "note-36");
    letter(&mut rt, "r");
    let result = page(&mut rt, -1, None);
    let mut newest = result.clone();
    send(&mut rt, Ok(result));
    wait_for(
        &mut rt,
        "the later page held with the ring still visible",
        |rt| {
            active(&rt.state, crate::state::FIRST)
                .unwrap()
                .thread
                .messages()
                .len()
                == 100
                && ringed(rt, "note-36")
        },
    );
    assert_eq!(reads(&rt).len(), 2, "refresh must make just one later read");
    assert_eq!(reads(&rt)[1].2, Read::Later("later".into()));
    assert_eq!(rect_of(&rt, "note-36"), position);

    newest.messages[0].body = "The newest message changed.".into();
    letter(&mut rt, "r");
    send(&mut rt, Ok(newest));
    wait_for(&mut rt, "the changed message held after refreshing", |rt| {
        active(&rt.state, crate::state::FIRST)
            .unwrap()
            .thread
            .messages()
            .last()
            .unwrap()
            .body
            == "The newest message changed."
    });
    assert_eq!(
        reads(&rt).len(),
        3,
        "refresh must make just one newest read"
    );
    assert_eq!(reads(&rt)[2].2, Read::Refresh);
    assert_eq!(rect_of(&rt, "note-36"), position);
}

#[test]
fn conversation_closing_drops_the_outstanding_read_and_never_continues_it() {
    let mut rt = window();
    launch(&mut rt, TARGET);
    wait_for(&mut rt, "the first request", |rt| reads(rt).len() == 1);
    let close = rect_of(&rt, crate::dialog::CLOSE_BUTTON).unwrap();
    click(&mut rt, close);
    wait_for(&mut rt, "the dialog closed", |rt| {
        active(&rt.state, crate::state::FIRST).is_none()
    });
    let answer = page(&mut rt, 0, Some("do not follow"));
    let send = rt
        .state
        .conversation_reads
        .as_mut()
        .unwrap()
        .replies
        .pop_front()
        .unwrap();
    assert!(
        send.send(Ok(answer)).is_err(),
        "the closed dialog still holds the reply channel"
    );
    for _ in 0..20 {
        rt.frame(0.);
    }
    assert_eq!(reads(&rt).len(), 1);
}

#[test]
fn conversation_shows_the_refusal_and_the_original_card_words() {
    let mut rt = window();
    launch(&mut rt, TARGET);
    send(
        &mut rt,
        Err(Failure::Refused(Refusal {
            code: "operator_carrier_required".into(),
            message: "Attested route required".into(),
        })),
    );
    wait_for(&mut rt, "the refusal and original message", |rt| {
        text_is_drawn(rt, "Agent Coordination refused to open their conversation.")
            && text_is_drawn(rt, FALLBACK)
    });
    assert!(!text_is_drawn(
        &rt,
        "There are no messages in their conversation."
    ));
    assert_eq!(reads(&rt).len(), 1, "only not_found falls back to newest");
}

#[test]
fn conversation_not_found_loads_newest_and_shows_the_original_card() {
    let mut rt = window();
    launch(&mut rt, TARGET);
    let sample: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/peer-thread-vectors-v2/refused-unknown-around.json"
    ))
    .unwrap();
    send(
        &mut rt,
        alfonso_core::wire::peers::decode(sample["reply"].to_string().as_bytes()),
    );
    wait_for(
        &mut rt,
        "the newest-page request or an incorrect empty state",
        |rt| {
            reads(rt).len() >= 2
                || text_is_drawn(rt, "There are no messages in their conversation.")
        },
    );
    assert_eq!(
        reads(&rt)
            .iter()
            .map(|(_, _, read)| read.clone())
            .collect::<Vec<_>>(),
        [Read::Around(TARGET.into()), Read::Newest],
        "not_found must request the newest page, not show an empty conversation"
    );
    let result = page(&mut rt, 0, Some("older"));
    send(&mut rt, Ok(result));
    wait_for(
        &mut rt,
        "the missing notice, card text and newest message in sight",
        |rt| {
            text_is_drawn(rt, "This message is not in their conversation.")
                && text_is_drawn(rt, FALLBACK)
                && here(rt, "note-0")
        },
    );
    assert_eq!(reads(&rt).len(), 2);
}

#[test]
fn conversation_arrows_step_and_c_copies_without_an_input_gate_operation() {
    let mut rt = window();
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    crate::gate::take_attempted();
    launch(&mut rt, "note-2");
    let result = page(&mut rt, 0, None);
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the initial ring", |rt| ringed(rt, "note-2"));
    press(&mut rt, Key::Up, Mods::default());
    assert!(ringed(&rt, "note-3"));
    letter(&mut rt, "c");
    assert_eq!(clipboard.content().unwrap().text(), "Words for message 3.");
    press(&mut rt, Key::Down, Mods::default());
    assert!(ringed(&rt, "note-2"));
    let later = rect_of(&rt, "conversation-down").unwrap();
    click(&mut rt, later);
    assert!(ringed(&rt, "note-1"));
    letter(&mut rt, "r");
    wait_for(&mut rt, "the refresh request", |rt| reads(rt).len() == 2);
    assert!(
        crate::gate::take_attempted().is_empty(),
        "pressing, stepping and refreshing must not ask the gate for any operation"
    );
}

#[test]
fn conversation_scroll_to_bottom_reads_just_one_later_page() {
    let mut rt = window();
    launch(&mut rt, "note-36");
    let mut result = page(&mut rt, 0, Some("older"));
    result.newer = Some("later".into());
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the initial ring", |rt| ringed(rt, "note-36"));
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.wheel(x, y, -20_000.);
    wait_for(&mut rt, "a later-page request from scrolling", |rt| {
        reads(rt).len() >= 2
    });
    assert_eq!(reads(&rt)[1].2, Read::Later("later".into()));
    let mut result = page(&mut rt, -1, None);
    result.newer = Some("later still".into());
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the later page held", |rt| {
        active(&rt.state, crate::state::FIRST)
            .unwrap()
            .thread
            .messages()
            .len()
            == 100
    });
    for _ in 0..20 {
        rt.frame(0.);
    }
    assert_eq!(reads(&rt).len(), 2);
    assert!(
        here(&rt, "note-0"),
        "later pages must not jump to their newest message"
    );
    rt.wheel(x, y, -20_000.);
    wait_for(
        &mut rt,
        "the second later-page request from scrolling again",
        |rt| reads(rt).len() >= 3,
    );
    assert_eq!(reads(&rt)[2].2, Read::Later("later still".into()));
}

#[test]
fn conversation_scroll_to_top_reads_an_older_page_without_following_it() {
    let mut rt = window();
    launch(&mut rt, "note-1");
    let result = page(&mut rt, 0, Some("older"));
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the initial ring", |rt| ringed(rt, "note-1"));
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    rt.wheel(x + w / 2., y + h / 2., 20_000.);
    wait_for(&mut rt, "an older-page request from the scroll", |rt| {
        reads(rt).len() == 2
    });
    assert_eq!(reads(&rt)[1].2, Read::Older("older".into()));
    let result = page(&mut rt, 1, Some("older still"));
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the older page held", |rt| {
        active(&rt.state, crate::state::FIRST)
            .unwrap()
            .thread
            .messages()
            .len()
            == 100
    });
    for _ in 0..20 {
        rt.frame(0.);
    }
    assert_eq!(reads(&rt).len(), 2);
}

fn go(rt: &mut Runtime<App>, forward: bool) {
    if cfg!(target_os = "macos") {
        press(
            rt,
            Key::Command(if forward { ']' } else { '[' }),
            Mods {
                cmd: true,
                logo: true,
                ..Mods::default()
            },
        );
    } else {
        press(
            rt,
            if forward { Key::Right } else { Key::Left },
            Mods {
                alt: true,
                ..Mods::default()
            },
        );
    }
}

#[test]
fn conversation_history_reopens_at_the_card_not_the_last_arrow_step() {
    let mut rt = window();
    launch(&mut rt, "note-25");
    let result = page(&mut rt, 0, None);
    send(&mut rt, Ok(result.clone()));
    wait_for(&mut rt, "the initial ring", |rt| ringed(rt, "note-25"));
    press(&mut rt, Key::Up, Mods::default());
    assert!(ringed(&rt, "note-26"));
    go(&mut rt, false);
    wait_for(&mut rt, "history back to the chat", |rt| {
        active(&rt.state, crate::state::FIRST).is_none()
    });
    go(&mut rt, true);
    send(&mut rt, Ok(result));
    wait_for(
        &mut rt,
        "the original message after history forward",
        |rt| ringed(rt, "note-25"),
    );
    assert_eq!(reads(&rt).len(), 2);
}

#[test]
fn conversation_three_hundred_messages_mount_only_the_rows_near_sight() {
    let mut rt = window();
    launch(&mut rt, "note-1");
    let result = page(&mut rt, 0, Some("older"));
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "the initial ring", |rt| ringed(rt, "note-1"));
    let [x, y, w, h] = rect_of(&rt, VIEWPORT).unwrap();
    for number in 1..6 {
        rt.wheel(x + w / 2., y + h / 2., 20_000.);
        let result = page(&mut rt, number, (number < 5).then_some("older"));
        send(&mut rt, Ok(result));
        wait_for(&mut rt, "the requested older page", |rt| {
            active(&rt.state, crate::state::FIRST)
                .unwrap()
                .thread
                .messages()
                .len()
                == (number as usize + 1) * 50
        });
    }
    rt.wheel(x + w / 2., y + h / 2., 20_000.);
    wait_for(&mut rt, "the oldest message in sight", |rt| {
        here(rt, "note-299")
    });
    assert_eq!(
        active(&rt.state, crate::state::FIRST)
            .unwrap()
            .thread
            .messages()
            .len(),
        300
    );
    let mounted = rt
        .elements()
        .iter()
        .filter(|e| e.role == "listitem" && e.key.as_ref().is_some_and(|k| k.starts_with("note-")))
        .count();
    println!("conversation (900×700): {mounted} of 300 message rows mounted");
    assert!(
        (1..40).contains(&mounted),
        "mounted {mounted} rows out of 300"
    );
}

#[test]
fn conversation_opens_in_a_scripted_window_without_writing_settings() {
    let root = std::env::temp_dir().join(format!(
        "alfonso-conversation-script-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    let config = root.clone();
    let mut rt = crate::app()
        .init(move || {
            let options = crate::state::Options {
                sample: true,
                ..Default::default()
            };
            let mut s = App::with_config(options, Some(&config), true);
            s.windows.first_mut().gate.look_only();
            s.conversation_reads = Some(TestReads::default());
            s
        })
        .headless_runtime((900., 700.), Env::new(false, 1.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    rt.frame(0.);
    assert!(rt.state.windows.first().gate.looks_only());
    launch(&mut rt, "note-36");
    let result = page(&mut rt, 0, None);
    send(&mut rt, Ok(result));
    wait_for(&mut rt, "a scripted read at the card message", |rt| {
        ringed(rt, "note-36")
    });
    letter(&mut rt, "c");
    assert_eq!(clipboard.content().unwrap().text(), "unchanged");
    press(&mut rt, Key::Escape, Mods::default());
    wait_for(&mut rt, "the dialog closed", |rt| {
        active(&rt.state, crate::state::FIRST).is_none()
    });
    let saved = std::fs::read_dir(&root)
        .ok()
        .is_some_and(|mut entries| entries.next().is_some());
    drop(rt);
    let _ = std::fs::remove_dir_all(root);
    assert!(!saved, "the scripted window wrote a settings file");
}
