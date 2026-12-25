//! Recorded chats, handed to a transcript as its reader does: the newest page
//! first, live words with older pages in between, the reply's stored copy,
//! what came after it, and records later than their messages.

use super::*;
use crate::rows::steps::tests::recorded::{PAGES, fixture, half_written, messages, under};
use crate::transcript::{Readable, Transcripts, display};
use crate::{notices, wake as wakes};

impl Bench {
    /// A new page in place of what is held.
    fn page(&mut self, messages: &[Message]) {
        let mut page = served(&[]);
        page.messages = messages.to_vec();
        self.chat.held.apply_alone(Update::Page(page));
        self.update().unwrap();
    }

    /// The reply as it stands now. Its words show at a pace, or all at once.
    fn written(&mut self, mut live: Live, now: Instant) {
        live.epoch = 1;
        let held = &self.chat.held;
        if let Some(reveal) = &mut self.chat.reveal {
            let copy = live.stored_copy(&held.messages);
            reveal.observe(&live, copy, now);
            reveal.step(&live, now);
            reveal.release(&live, copy, self.chat.live);
        }
        self.chat.held.live = Some(live);
        self.update().unwrap();
    }
}

#[test]
fn recorded_chats_have_the_parts_made_from_the_top_after_every_change() {
    let mut chats: Vec<(&str, Vec<Message>)> =
        PAGES.iter().map(|path| (*path, messages(path))).collect();
    // One long chat of all of them, so that older pages end in the middle of
    // any of them.
    let long = chats
        .iter()
        .flat_map(|(path, messages)| under(path, messages.clone()))
        .collect();
    chats.push(("all", long));
    for (nth, (path, mut stored)) in chats.into_iter().enumerate() {
        assert!(!stored.is_empty(), "{path}");
        // Numbered in one row, as those of one chat are.
        for (at, message) in stored.iter_mut().enumerate() {
            message.ordinal = Some(at as u64);
        }
        let newest = newest_assistant(&stored).unwrap_or(stored.len() - 1);
        let mut chat = Chat::new();
        chat.app.names.insert("agent-1".into(), "Ada".into());
        let mut bench = Bench::new(chat);
        let mut from = newest - (newest / 3).min(8);
        bench.page(&stored[from..newest]);
        bench.chat.live = true;
        bench.update().unwrap();
        let mut now = Instant::now();
        if nth % 2 == 0 {
            let mut reveal = Reveal::new(&stored[newest].message_id);
            reveal.epoch = 1;
            bench.chat.reveal = Some(reveal);
        }
        let parts = stored[newest].parts.len();
        for (step, at) in (0..parts).enumerate() {
            for share in [1, 4] {
                now += Duration::from_millis(80);
                bench.written(half_written(&stored[newest], at, share), now);
            }
            if step % 2 == 1 && from > 0 {
                let older = from - from.min(3);
                bench.older(stored[older..from].to_vec());
                bench.update().unwrap();
                from = older;
            }
            // A runner can store the reply's start before the rest of it.
            if at == parts / 2 {
                let mut start = stored[newest].clone();
                start.parts.truncate(at);
                start.orders.truncate(at);
                bench.turns([start]);
                bench.update().unwrap();
            }
        }
        bench.turns([stored[newest].clone()]);
        bench.update().unwrap();
        for _ in 0..3 {
            now += Duration::from_millis(400);
            if let Some(live) = bench.chat.held.live.clone() {
                bench.written(live, now);
            }
        }
        bench.chat.held.live = None;
        bench.chat.reveal = None;
        bench.update().unwrap();
        for message in &stored[newest + 1..] {
            bench.turns([message.clone()]);
            bench.update().unwrap();
        }
        bench.chat.live = false;
        bench.update().unwrap();
        while from > 0 {
            let older = from - from.min(7);
            bench.older(stored[older..from].to_vec());
            bench.update().unwrap();
            from = older;
        }
        assert_eq!(bench.chat.held.messages.len(), stored.len(), "{path}");
        // Old messages are let go again, and the day changes.
        bench.page(&stored[stored.len() / 2..]);
        bench.chat.now += DAY;
        bench.update().unwrap();
    }
}

#[test]
fn recorded_live_words_have_the_parts_made_from_the_top_frame_by_frame() {
    let watches = [
        (
            "phone-reader-closing-word-v1/01-page-with-word.json",
            "phone-reader-closing-word-v1/05-ordered",
            2..=7,
            "phone-reader-closing-word-v1/08-page-after-the-run.json",
        ),
        (
            "phone-reader-say-v3/01-newest-page.json",
            "phone-reader-chat-arrival-v1/call-before-text",
            2..=4,
            "phone-reader-chat-arrival-v1/call-before-text-page.json",
        ),
        (
            "phone-reader-say-v3/01-newest-page.json",
            "phone-reader-chat-arrival-v1/reasoning-first",
            2..=4,
            "phone-reader-chat-arrival-v1/reasoning-first-page.json",
        ),
    ];
    for (before, frames, numbers, after) in watches {
        let mut bench = Bench::new(Chat::new());
        bench.page(&under("before", messages(before)));
        bench.chat.live = true;
        let mut blocks = 0;
        for number in numbers {
            let frame = fixture(format!("{frames}-{number:02}-watch-notice.json"));
            let notice = Update::Display(display(&frame).unwrap());
            bench.chat.held.apply_alone(notice);
            blocks += bench.update().unwrap().blocks;
        }
        assert!(blocks > 0, "{frames} writes no reply");
        // Its stored copy, and what else the later page holds.
        bench.turns(messages(after));
        bench.update().unwrap();
        bench.chat.live = false;
        bench.update().unwrap();
    }
}

#[test]
fn what_woke_the_fonso_arrives_after_its_messages() {
    let folder = "phone-reader-wake-notice-record-v2";
    let key = ("opencode2".into(), "ses_aft_notice_samples".into());
    let now = Instant::now();
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let stored = page(&fixture(format!("{folder}/01-page.json"))).unwrap();
    chats.apply_test(&key, Update::Page(stored.clone()));
    let mut bench = Bench::new(Chat::new());
    // The transcripts of an app give no one of theirs away, so what this one
    // learned is written into another.
    let take = |bench: &mut Bench, chats: &Transcripts| {
        let chat = chats.of(&key).unwrap();
        bench.chat.held.wakes = chat.wakes.clone();
        bench.chat.held.notice_records = chat.notice_records.clone();
        bench.chat.held.notices = chat.notices.clone();
        bench.written_into = true;
        bench.update().unwrap()
    };
    let half = stored.messages.len() / 2;
    bench.page(&stored.messages[half..]);
    let asked = chats.begin_wakes(&key, now).unwrap();
    let records = wakes::decode_records(&fixture(format!("{folder}/02-wake-records.json")));
    let records = records.map_err(wakes::ReadError::Failed);
    chats.apply_wakes(&key, &asked, records, now);
    assert!(take(&mut bench, &chats).messages > 0);
    // These come after their records.
    bench.older(stored.messages[..half].to_vec());
    bench.update().unwrap();
    let riding = notices::decode(&fixture(format!("{folder}/04-notices-riding.json")));
    chats.apply_notices(&key, &["ck_one".into()], riding);
    assert_eq!(take(&mut bench, &chats).messages, 1);
}
