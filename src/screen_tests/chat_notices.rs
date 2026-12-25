use std::{path::Path, time::Instant};

use alfonso_core::wire::{
    ask_calls::Standing,
    notices,
    transcript::{Readable, Transcripts, Update, page},
    wake,
};
use rune::Runtime;

use super::{settle, window_of};
use crate::{
    chat::{items::Item, levels::Level, live, pane::Made},
    state::App,
};

fn sample(name: &str) -> Vec<u8> {
    std::fs::read(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/phone-reader-wake-notice-record-v2")
            .join(format!("{name}.json")),
    )
    .unwrap()
}

fn tool_result(collapse: bool, second: bool) -> Runtime<App> {
    use crate::chat::{
        items::{Entry, Notice},
        levels::Kind,
    };
    let mut work = crate::chat::sample::named("whole")
        .unwrap()
        .items
        .into_iter()
        .find(|item| matches!(item, Item::Work {id, ..} if id == "w3"))
        .unwrap();
    let Item::Work { entries, .. } = &mut work else {
        unreachable!()
    };
    let Entry::Call(call) = &mut entries[0] else {
        unreachable!()
    };
    call.title = "Read the board".into();
    let Entry::Notice(notice) = &mut entries[1] else {
        unreachable!()
    };
    notice.text = "The context is nearly full.".into();
    notice.whole = "The context is nearly full.\nReview the older results.".into();
    if second {
        entries.insert(
            2,
            Entry::Notice(Notice {
                id: "second".into(),
                from: "Clock".into(),
                text: "It is noon.".into(),
                whole: "It is noon.".into(),
                time: String::new(),
                woke: None,
            }),
        );
    }
    let mut rt = window_of((1080., 820.));
    rt.update(move |s, tx| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        s.show_alone(agent.clone());
        let mut view = Level::Everything.view();
        view.kind_mut(Kind::Rides).collapse = collapse;
        s.chat_levels.set(Level::Everything, view);
        s.chat_pick(tx.window_key(), &agent, Level::Everything);
        s.chats.get_mut(&agent).unwrap().replace(
            vec![work],
            false,
            String::new(),
            Made {
                mark: 992,
                messages: 1,
                simple_reads: 0,
                says: false,
            },
        );
        tx.focus(crate::holder::pane_key(2), false);
    });
    settle(&mut rt, 8);
    rt
}

#[test]
fn hovering_the_collapsed_result_icon_shows_each_full_notice_but_not_on_the_call_title() {
    for second in [false, true] {
        let mut rt = tool_result(true, second);
        let icons: Vec<_> = rt
            .elements()
            .into_iter()
            .filter(|e| {
                !e.exiting
                    && e.visible[3] > 0.
                    && e.label
                        .as_deref()
                        .is_some_and(|s| s.starts_with("Came with the result:"))
            })
            .collect();
        assert_eq!(icons.len(), 1);
        assert!(super::rect_of(&rt, "notice-n2").is_none());
        let mut expected =
            "Magic Context: The context is nearly full.\nReview the older results.".to_owned();
        if second {
            expected.push_str("\n\nClock: It is noon.");
        }
        let [x, y, w, h] = icons[0].rect;
        rt.pointer_move(x + w / 2., y + h / 2.);
        settle(&mut rt, 60);
        assert_eq!(
            rt.help_tooltip().map(|(words, _)| words.to_owned()),
            Some(expected)
        );
        rt.pointer_move(x - 25., y + h / 2.);
        settle(&mut rt, 60);
        assert!(rt.help_tooltip().is_none());
    }
}

#[test]
fn expanding_the_notices_keeps_their_own_rows_instead_of_the_hover_icon() {
    let rt = tool_result(false, true);
    assert!(super::rect_of(&rt, "notice-n2").is_some());
    assert!(super::rect_of(&rt, "notice-second").is_some());
    assert!(!rt.elements().iter().any(|e| {
        e.label
            .as_deref()
            .is_some_and(|s| s.starts_with("Came with the result:"))
    }));
}

/// One arrival as the chat draws it.
#[derive(Debug)]
struct Shown {
    /// The key of its element in the window.
    key: String,
    /// Its words.
    words: String,
    /// The line under its name: "Ended", "Still running".
    subject: Option<String>,
}

/// A window on the sample chat this file reads from `fixtures/`: seven
/// wakes, some delivering a module's own notice. Returns it with its
/// arrivals in the order they are drawn.
fn pointed_wake_window() -> (Runtime<App>, Vec<Shown>) {
    let key = ("opencode2".into(), "ses_aft_notice_samples".into());
    let now = Instant::now();
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    chats.apply_test(&key, Update::Page(page(&sample("01-page")).unwrap()));
    let asked = chats.begin_wakes(&key, now).unwrap();
    chats.apply_wakes(
        &key,
        &asked,
        wake::decode_records(&sample("02-wake-records")).map_err(wake::ReadError::Failed),
        now,
    );
    let calls = ["ck_one".into()];
    chats.begin_notices(&key, &calls);
    chats.apply_notices(&key, &calls, notices::decode(&sample("04-notices-riding")));
    let chat = chats.of(&key).unwrap();
    let held = live::Held {
        zone: alfonso_core::clock::Zone::Utc,
        // The newest message's day is today, as when the chat was recorded.
        now: chat
            .messages
            .iter()
            .filter_map(|message| message.created_at_ms)
            .max()
            .unwrap_or(0),
        messages: &chat.messages,
        wakes: &chat.wakes,
        notice_records: &chat.notice_records,
        rode: &chat.notices,
        writing: &[],
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live: false,
    };
    let items = live::items(&held, "Fonso", &|_| None);
    let arrivals = items.iter().filter_map(|item| match item {
        Item::Arrivals(arrivals) => Some(arrivals),
        _ => None,
    });
    let rows = arrivals
        .flat_map(|block| &block.rows)
        .map(|row| Shown {
            key: format!("message-{}", row.id),
            words: row.text.clone(),
            subject: row.subject.clone(),
        })
        .collect();

    // Tall enough that every arrival is in sight at once, with the room a
    // chat at rest keeps under its last row.
    let mut rt = window_of((1250., 1060.));
    rt.update(move |s, tx| {
        let agent = crate::rail::order(&s.model, None)[0].id.clone();
        s.show_alone(agent.clone());
        s.chat_pick(tx.window_key(), &agent, Level::Everything);
        s.chats.get_mut(&agent).unwrap().replace(
            items,
            false,
            String::new(),
            Made {
                mark: 991,
                messages: 7,
                simple_reads: 0,
                says: false,
            },
        );
        tx.focus(crate::holder::pane_key(2), false);
    });
    settle(&mut rt, 4);
    (rt, rows)
}

#[test]
fn pointed_wakes_draw_the_writers_record_when_served_and_their_own_items_otherwise() {
    let (rt, rows) = pointed_wake_window();
    let expected = [
        "Upload TestFlight 428",
        "Upload TestFlight 428",
        "Background command failed.",
        "Background command timed out.",
        "Watch the build log",
        "Browser task finished.",
        // The seventh wake names a module's notice and brought a second
        // one. No record is served for it, so both of its items draw.
        "Background command stopped.",
        "The review worker is waiting for an answer.",
    ];
    assert_eq!(
        rows.len(),
        expected.len(),
        "one arrival per notice: {rows:?}"
    );
    let drawn = rt.elements();
    for (Shown { key, words, .. }, expected) in rows.iter().zip(expected) {
        assert!(words.starts_with(expected), "{key}: {words}");
        assert_eq!(
            drawn
                .iter()
                .filter(|e| e.key.as_ref() == Some(key) && !e.exiting && e.visible[3] > 0.)
                .count(),
            1,
            "{key} is visible once"
        );
    }
}

/// The fifth wake is a watch that saw its pattern while the command went
/// on. Its arrival says so, and what was printed; it does not say the
/// command ended.
#[test]
fn a_watch_that_matched_is_not_drawn_as_a_command_that_ended() {
    let (_, rows) = pointed_wake_window();
    let watch = &rows[4];
    assert_eq!(watch.subject.as_deref(), Some("Watch matched"));
    assert_eq!(
        watch.words,
        "Watch the build log \u{b7} 1 m 35 s so far \u{b7} Printed \u{201c}error: build failed\u{201d}"
    );
    // A command that finished still says so.
    assert_eq!(rows[1].subject.as_deref(), Some("Ended"));
    assert_eq!(rows[1].words, "Upload TestFlight 428 \u{b7} 22 m 00 s");
}

#[test]
#[ignore = "writes a PNG and needs an off-screen GPU"]
fn capture_pointed_wake_chat() {
    use rune::render::write_png;

    let path =
        std::path::PathBuf::from(std::env::var_os("WAKE_CAPTURE").expect("set WAKE_CAPTURE"));
    let (mut rt, _) = pointed_wake_window();
    let (width, height) = (1250, 1000);
    let pixels = super::gpu::Pictures::sized(width, height).capture(&mut rt);
    write_png(&path, width, height, &pixels).unwrap();
}
