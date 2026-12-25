//! Recorded chats, handed in as an app gets them: the newest page first, then
//! live words, stored messages in their place, and older pages in between.

use std::path::{Path, PathBuf};

use super::*;
use crate::ask_calls::Standing;
use crate::clock::Zone;
use crate::rows::live::{Held, Writing, items_with_origins};
use crate::tool_display::{self, PinView, ViewAnswer};
use crate::transcript::{
    Block, BlockKind, Live, Message, Part as Stored, Readable, Role, Transcript, Transcripts,
    Update, display, page,
};
use crate::{notices, wake};

/// Every recorded page the tests of `rows/live.rs` and of the stretches'
/// words make items of.
pub(in crate::rows) const PAGES: [&str; 26] = [
    "phone-reader-say-v3/01-newest-page.json",
    "phone-reader-say-v3/04-newest-page-without-say.json",
    "phone-reader-say-diff-v1/01-newest-page.json",
    "phone-reader-say-diff-v2/01-newest-page.json",
    "phone-reader-send-held-v1/06-page-taken.json",
    "phone-reader-live-ids-v3/09-page-run-ended.json",
    "phone-reader-runner-entry-v1/01-newest-page.json",
    "phone-reader-host-frames-v2/01-newest-page.json",
    "phone-reader-fallback-reason-v2/01-newest-page.json",
    "phone-reader-chat-arrival-v1/final-text-first-page.json",
    "phone-reader-chat-arrival-v1/final-text-first-page-ordered.json",
    "phone-reader-closing-word-v1/01-page-with-word.json",
    "phone-reader-closing-word-v1/02-simple-page-with-word.json",
    "phone-reader-closing-word-v1/03-page-without-word.json",
    "phone-reader-closing-word-v1/08-page-after-the-run.json",
    "phone-reader-reply-method-v3/02-page-split-after-say.json",
    "phone-reader-reply-method-v3/03-page-split-no-say.json",
    "phone-reader-reply-method-v3/14-newest-page-turn-ends.json",
    "phone-reader-reply-method-v5/15-text-turn-running-simple-page.json",
    "phone-reader-reply-method-v5/16-text-turn-ended-simple-page.json",
    "phone-reader-turn-facts-hosts-v1/01-opencode2-both.json",
    "phone-reader-turn-facts-hosts-v1/03-pi-both.json",
    "phone-reader-turn-facts-hosts-v1/05-claude-code-both.json",
    "phone-reader-turn-facts-hosts-v1/07-broca-both.json",
    "phone-reader-basal-tool-views-v3/01-page.json",
    "phone-reader-aft-read-side-v2/01-page.json",
];

pub(in crate::rows) fn fixture(path: impl AsRef<Path>) -> Vec<u8> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    let path: PathBuf = root.join(path);
    std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

pub(in crate::rows) fn messages(path: &str) -> Vec<Message> {
    page(&fixture(path)).unwrap().messages
}

/// `messages` under other ids, since the recorded chats number theirs alike.
pub(in crate::rows) fn under(name: &str, mut messages: Vec<Message>) -> Vec<Message> {
    for message in &mut messages {
        message.message_id = format!("{name}:{}", message.message_id);
    }
    messages
}

/// `messages` and the replies being written as items, with what `chat` holds
/// beside its messages.
fn items(messages: &[Message], replies: &[&Live], live: bool, chat: &Transcript) -> Vec<Item> {
    let writing: Vec<Writing> = replies
        .iter()
        .map(|reply| Writing::new(reply, None, None, live))
        .collect();
    let held = Held {
        zone: Zone::Utc,
        now: 0,
        messages,
        wakes: &chat.wakes,
        notice_records: &chat.notice_records,
        rode: &chat.notices,
        writing: &writing,
        standing: &|_, _| (Standing::Checking, None),
        recipient: &|_, _| None,
        live,
    };
    items_with_origins(&held, "Alma", &|_| None).0
}

/// How `message` stood when it was written up to its part `at`, and that part
/// up to `share` of four quarters.
pub(in crate::rows) fn half_written(message: &Message, at: usize, share: usize) -> Live {
    let blocks = (0u64..)
        .zip(&message.parts[..=at])
        .filter_map(|(order, part)| {
            let (kind, text) = match part {
                Stored::Text(text) => (BlockKind::Text, text.as_str()),
                Stored::Reasoning { text, .. } => (BlockKind::Reasoning, text.as_str()),
                Stored::Tool { tool, call_id, .. } => {
                    let mut block = Block::passage(order, BlockKind::Tool, "");
                    block.tool = Some(tool.clone());
                    block.call_id = call_id.as_deref().map(str::to_string);
                    return Some(block);
                }
                _ => return None,
            };
            let letters = text.chars().count();
            let shown = if order as usize == at {
                letters * share / 4
            } else {
                letters
            };
            let words: String = text.chars().take(shown).collect();
            Some(Block::passage(order, kind, &words))
        })
        .collect();
    Live::of_blocks(&message.message_id, blocks, false)
}

impl Bench {
    /// Takes the chat's items as they are now, with the last part and every
    /// second one of the others said to be open, and then has the person
    /// press a line in each view.
    fn next(&mut self, items: Vec<Item>) {
        let last = match items.last() {
            Some(Item::Work { entries, .. }) => entries.last().map(Entry::id),
            item => item.map(Item::id),
        };
        let last = last.unwrap_or_default().to_string();
        let touched = self.take(items, &|key| key == last || key.len() % 2 == 0);
        self.update(&touched).unwrap();
        self.press();
    }

    fn press(&mut self) {
        for nth in 0..self.views.len() {
            let lines: Vec<(Arc<str>, bool)> = self.views[nth]
                .view
                .rows()
                .filter_map(|row| match row.what {
                    What::Line { open, .. } => Some((row.key.clone(), open)),
                    _ => None,
                })
                .collect();
            if let Some((key, open)) = lines.get(nth % lines.len().max(1)) {
                let change = ViewChange::Opened {
                    key: key.clone(),
                    open: !open,
                };
                self.set(nth, change).unwrap();
            }
        }
    }
}

#[test]
fn recorded_chats_have_the_rows_made_from_the_top_after_every_change() {
    let mut chats: Vec<(&str, Vec<Message>)> =
        PAGES.iter().map(|path| (*path, messages(path))).collect();
    // One long chat of all of them, so that older pages come in the middle of
    // it, too.
    let long = chats
        .iter()
        .flat_map(|(path, messages)| under(path, messages.clone()))
        .collect();
    chats.push(("all", long));
    let none = Transcript::default();
    for (path, stored) in chats {
        assert!(!stored.is_empty(), "{path}");
        let mut bench = Bench::new(all_settings());
        let newest = stored
            .iter()
            .rposition(|message| message.role == Role::Assistant)
            .unwrap_or(stored.len() - 1);
        // The newest page without the reply that is still to be written.
        let mut from = newest - (newest / 3).min(8);
        bench.next(items(&stored[from..newest], &[], false, &none));
        bench.set_all(&ViewChange::Working(true)).unwrap();
        let mut steps = 0;
        for at in 0..stored[newest].parts.len() {
            for share in 1..=4 {
                let reply = half_written(&stored[newest], at, share);
                bench.next(items(&stored[from..newest], &[&reply], true, &none));
                steps += 1;
                if steps % 3 == 0 && from > 0 {
                    from -= from.min(3);
                    bench.next(items(&stored[from..newest], &[&reply], true, &none));
                }
            }
        }
        // The reply is stored, then what came after it.
        for end in newest + 1..=stored.len() {
            bench.next(items(&stored[from..end], &[], true, &none));
        }
        bench.set_all(&ViewChange::Working(false)).unwrap();
        while from > 0 {
            from -= from.min(7);
            bench.next(items(&stored[from..], &[], false, &none));
        }
        for level in Level::ALL {
            bench.set_all(&ViewChange::Level(level.view())).unwrap();
        }
        // Old messages are let go again.
        bench.next(items(&stored[stored.len() / 2..], &[], false, &none));
    }
}

#[test]
fn recorded_live_words_have_the_rows_made_from_the_top_frame_by_frame() {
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
        let key = ("broca".to_owned(), "alfonso:head".to_owned());
        let mut chats = Transcripts::default();
        chats.apply_test(&key, Update::Readable(Readable::Ready));
        let stored = messages(before);
        let mut bench = Bench::new(all_settings());
        bench.set_all(&ViewChange::Working(true)).unwrap();
        let mut seen = 0;
        for number in numbers {
            let frame = fixture(format!("{frames}-{number:02}-watch-notice.json"));
            chats.apply_test(&key, Update::Display(display(&frame).unwrap()));
            let chat = chats.of(&key).unwrap();
            let replies: Vec<&Live> = chat.finished.iter().chain(&chat.live).collect();
            seen = seen.max(replies.len());
            let from = stored.len() * 2 / (number + 1);
            bench.next(items(
                &stored[from.min(stored.len())..],
                &replies,
                true,
                chat,
            ));
        }
        assert!(seen > 0, "{frames} writes no reply");
        bench.set_all(&ViewChange::Working(false)).unwrap();
        let after: Vec<Message> = stored
            .into_iter()
            .chain(under("after", messages(after)))
            .collect();
        bench.next(items(&after, &[], false, &Transcript::default()));
    }
}

#[test]
fn what_woke_the_fonso_arrives_after_its_messages() {
    let folder = "phone-reader-wake-notice-record-v2";
    let key = ("opencode2".into(), "ses_aft_notice_samples".into());
    let now = std::time::Instant::now();
    let mut chats = Transcripts::with_notice_records(true);
    chats.apply_test(&key, Update::Readable(Readable::Ready));
    let stored = page(&fixture(format!("{folder}/01-page.json"))).unwrap();
    chats.apply_test(&key, Update::Page(stored));
    let mut bench = Bench::new(all_settings());
    let mut take = |chats: &Transcripts| {
        let chat = chats.of(&key).unwrap();
        for from in [chat.messages.len() / 2, 0] {
            bench.next(items(&chat.messages[from..], &[], false, chat));
        }
    };
    take(&chats);
    let asked = chats.begin_wakes(&key, now).unwrap();
    let records = wake::decode_records(&fixture(format!("{folder}/02-wake-records.json")));
    chats.apply_wakes(&key, &asked, records.map_err(wake::ReadError::Failed), now);
    take(&chats);
    let riding = notices::decode(&fixture(format!("{folder}/04-notices-riding.json")));
    chats.apply_notices(&key, &["ck_one".into()], riding);
    take(&chats);
}

#[test]
fn records_and_views_reword_the_calls_they_are_of_in_bursts() {
    for (folder, wait) in [
        ("phone-reader-basal-tool-views-v2", false),
        ("phone-reader-basal-tool-views-v3", true),
        ("phone-reader-aft-read-side-v2", false),
        ("phone-reader-aft-read-side-v2", true),
    ] {
        let stored = messages(&format!("{folder}/01-page.json"));
        let views = tool_display::views(&fixture(format!("{folder}/02-views.json"))).unwrap();
        let records = tool_display::records(&fixture(format!("{folder}/03-records.json"))).unwrap();
        let none = Transcript::default();
        let mut bench = Bench::new(all_settings());
        let whole = items(&stored, &[], false, &none);
        if !wait {
            bench.next(whole.clone());
        }
        let mut reworded = 0;
        for (pin, answer) in views.values {
            if let ViewAnswer::Kept(PinView::View(view)) = answer {
                bench
                    .facts
                    .summaries
                    .insert(pin.clone(), *view.summary.unwrap());
                let touched = bench.parts.views([&*pin], &bench.facts);
                reworded += usize::from(!touched.is_empty());
                bench.update(&touched).unwrap();
            }
        }
        assert_eq!(
            reworded == 0,
            wait,
            "only calls the chat holds are reworded"
        );
        let calls: Vec<_> = records.calls.values.into_iter().collect();
        assert!(calls.len() >= 5);
        for (nth, burst) in calls.chunks(calls.len().div_ceil(3)).enumerate() {
            for (call, record) in burst {
                let record = record.record.clone().unwrap();
                bench.facts.records.insert(call.clone(), record);
            }
            let keys = burst.iter().map(|(call, _)| call.as_str());
            let touched = bench.parts.records(keys, &bench.facts);
            bench.update(&touched).unwrap();
            // The calls themselves come after the first of their records.
            if wait && nth == 0 {
                bench.next(whole.clone());
            }
        }
    }
}
