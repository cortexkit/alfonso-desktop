//! The words a person is reading stand still. What arrives in an open chat
//! joins at its end, and the rest makes room for it smoothly. Each test plays
//! a chat at sixty frames a second and follows every row from one frame to
//! the next, since a picture taken once all has settled shows no hop.

use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::chat_replay::Replay;
use super::chat_steps::{block, notice, page, replay, tool, word};
use super::*;
use crate::chat::levels::Level;

const FRAME: f64 = 1. / 60.;
/// The farthest a row may go in one frame, in points. Rune's growth goes at
/// most 16 points a frame, and the words that appear meanwhile add a little.
/// A row that is put in at once is taller than this.
const STEP: f32 = 24.;
/// How far the rows have to go in all before something counts as having
/// pushed them, in points.
const PUSH: f32 = 17.;

/// The rows in sight, by key, with where each starts.
fn rows(rt: &Runtime<App>) -> BTreeMap<String, f32> {
    let elements = rt.elements();
    let Some([_, top, _, height]) = rect_of(rt, "chat-2") else {
        let keys: Vec<_> = elements.iter().filter_map(|e| e.key.as_deref()).collect();
        let words: Vec<_> = elements.iter().filter_map(|e| e.text.as_deref()).collect();
        panic!("no chat is drawn, but {keys:?} and {words:?}");
    };
    let list = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("rows-2"))
        .expect("the list is drawn");
    let inside = format!("{}/", list.path);
    elements
        .iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| {
            let key = element.path.strip_prefix(&inside)?;
            let [_, y, _, h] = element.rect;
            let shown = !key.contains('/') && y + h > top && y < top + height;
            shown.then(|| (key.to_owned(), y))
        })
        .collect()
}

/// What a person reads of a chat, from one frame to the next. A row can get
/// another key when its message is stored, so [`watch_for`]'s comparison by
/// key misses a passage that goes and comes back, or stands elsewhere, under
/// a new one. This follows the words themselves.
#[derive(Default)]
struct Words {
    /// The start of each passage in sight, and where it stands.
    before: BTreeMap<String, f32>,
    /// Passages that went from the middle of the chat, and when.
    gone: BTreeMap<String, String>,
    faults: Vec<String>,
}

impl Words {
    /// How much of a passage tells it from the others.
    const START: usize = 24;

    fn see(&mut self, rt: &Runtime<App>, what: &str) {
        let Some([_, top, _, height]) = rect_of(rt, "chat-2") else {
            return;
        };
        let mut every: BTreeMap<String, Vec<f32>> = BTreeMap::new();
        for element in rt.elements() {
            let row = element.path.split_once("/rows-2/").map(|(_, row)| row);
            let foot = |row: &str| FOOT.contains(&row.split('/').next().unwrap());
            let [_, y, _, h] = element.rect;
            if let (Some(row), Some(words)) = (row, element.text.as_deref())
                && !element.exiting
                && !foot(row)
                && y + h > top
                && y < top + height
            {
                // Passages shorter than this are times, sizes and counts,
                // which change in place.
                let start: String = words.chars().take(Self::START).collect();
                if start.chars().count() >= 14 {
                    every.entry(start).or_default().push(y);
                }
            }
        }
        // A passage being written starts with what it showed before.
        let stands = |start: &str| {
            let first: String = start.chars().take(14).collect();
            every.keys().any(|now| now.starts_with(&first))
        };
        for (start, y) in &self.before {
            // One that leaves at the top was pushed out of sight.
            if !stands(start) && *y > top + 60. {
                self.gone.insert(start.clone(), what.to_owned());
            }
        }
        // Where the same words stand twice, neither can be followed.
        let now: BTreeMap<String, f32> = every
            .iter()
            .filter(|(_, places)| places.len() == 1)
            .map(|(start, places)| (start.clone(), places[0]))
            .collect();
        for start in now.keys() {
            if let Some(went) = self.gone.remove(start) {
                self.faults
                    .push(format!("“{start}” went at {went} and came back at {what}"));
            }
        }
        let both: Vec<_> = self
            .before
            .iter()
            .filter_map(|(start, was)| Some((start, *was, *now.get(start)?)))
            .collect();
        for (one, was, is) in &both {
            for (other, other_was, other_is) in &both {
                if other_was - was > 4. && is - other_is > 4. {
                    self.faults
                        .push(format!("“{one}” passed “{other}” at {what}"));
                }
            }
        }
        self.before = now;
    }
}

/// What a second of frames showed: the farthest any row went in one frame and
/// which one, and how far the rows went in all.
struct Seen {
    step: f32,
    row: String,
    way: f32,
}

/// The rows that stand under everything the chat says: the Working line and
/// the chat's end. While a chat doesn't fill its pane they go down at once
/// with what is put above them, and the words above stand still.
const FOOT: [&str; 2] = ["now", "end"];

/// Runs a second and holds the rows to their order: none may pass another
/// while both are in sight.
fn watch(rt: &mut Runtime<App>, what: &str) -> Seen {
    watch_for(rt, what, 60, &mut Words::default())
}

fn watch_for(rt: &mut Runtime<App>, what: &str, frames: usize, words: &mut Words) -> Seen {
    let first = rows(rt);
    let mut before = first.clone();
    let mut seen = Seen {
        step: 0.,
        row: String::new(),
        way: 0.,
    };
    for _ in 0..frames {
        rt.frame(FRAME);
        words.see(rt, what);
        let now = rows(rt);
        let both: Vec<_> = before
            .iter()
            .filter_map(|(key, was)| Some((key, *was, *now.get(key)?)))
            .collect();
        for (key, was, is) in &both {
            if !FOOT.contains(&key.as_str()) && (is - was).abs() > seen.step {
                seen.step = (is - was).abs();
                seen.row = (*key).clone();
            }
            for (other, other_was, other_is) in &both {
                assert!(
                    was.total_cmp(other_was) == is.total_cmp(other_is)
                        || (was - other_was).abs() < 0.5,
                    "{what}: {key} passed {other}"
                );
            }
        }
        before = now;
    }
    for (key, was) in &first {
        if let Some(is) = before.get(key) {
            seen.way = seen.way.max((is - was).abs());
        }
    }
    seen
}

/// Sends frames of a reply one after the other.
struct Sender(u64);

impl Sender {
    fn send(&mut self, replay: &mut Replay, frames: &[Value]) {
        replay.display(&notice(self.0, frames));
        self.0 += frames.len() as u64;
    }
}

const THOUGHT: &str = "The machine may still be asleep, so the first command could take a while. \
    If it does, the second one waits for it, and the order of the two answers says nothing about \
    which of them was faster. ";

#[test]
fn what_arrives_glides_in_at_the_end() {
    for level in [Level::Everything, Level::Activity] {
        let mut replay = replay(level).moving();
        let mut stream = Sender(2);
        let mut glided = 0;
        let thinking: Vec<Value> = (0..12).map(|_| word(0, THOUGHT)).collect();
        // Enough to fill the pane, so that its end has something to push up.
        stream.send(&mut replay, &[block(0, "reasoning")]);
        stream.send(&mut replay, &thinking);
        stream.send(
            &mut replay,
            &[block(1, "text"), word(1, &THOUGHT.repeat(14))],
        );
        for _ in 0..240 {
            replay.rt.frame(FRAME);
        }
        // The next places of the message, one after the other.
        for call in (2..26).step_by(2) {
            let arrivals: [(&str, Vec<Value>); 3] = [
                ("a call", vec![block(call, "tool"), tool(call, false)]),
                ("its end", vec![tool(call, true)]),
                (
                    "a passage",
                    vec![block(call + 1, "text"), word(call + 1, &THOUGHT.repeat(3))],
                ),
            ];
            for (what, frames) in arrivals {
                stream.send(&mut replay, &frames);
                let seen = watch(&mut replay.rt, what);
                assert!(
                    seen.step <= STEP,
                    "{what} at {level:?} moved {} by {} points in one frame",
                    seen.row,
                    seen.step
                );
                glided += usize::from(seen.way > PUSH);
            }
        }
        assert!(glided > 3, "nothing pushed the rows at {level:?}: {glided}");
    }
}

/// The recorded chats whose history and live stream each come over one watch,
/// as this window can play them.
const RECORDED: [&str; 3] = [
    "call-id-used-again",
    "each-tool-ends-by-itself",
    "message-before-its-tools-end",
];

/// Chat Views' recordings (`fixtures/phone-reader-events-v2`), played event by
/// event at every level of detail: a step's words, its calls and their ends in
/// the order they really come, and the saved copy that takes their place.
#[test]
fn no_recorded_chat_moves_a_row_past_another() {
    let mut pushed = 0;
    let mut jumps = Vec::new();
    for name in RECORDED {
        let path = format!(
            "{}/fixtures/phone-reader-events-v2/{name}.jsonl",
            env!("CARGO_MANIFEST_DIR")
        );
        let lines: Vec<Value> = std::fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        for level in Level::ALL {
            pushed += play(name, level, &lines, &mut jumps);
        }
    }
    assert!(
        jumps.is_empty(),
        "{} jumps:\n{}",
        jumps.len(),
        jumps.join("\n")
    );
    assert!(pushed > 0, "nothing in any chat pushed a row");
}

/// Plays one recording and counts the events that pushed a row. Each event
/// that moved a row too far in one frame, and each passage that changed its
/// place or came back after it had gone, goes into `jumps`.
fn play(name: &str, level: Level, lines: &[Value], jumps: &mut Vec<String>) -> usize {
    let mut methods = BTreeMap::new();
    let mut replay: Option<Replay> = None;
    let mut words = Words::default();
    let mut pushed = 0;
    for (at, line) in lines.iter().enumerate() {
        let stream = line["stream"].as_u64().unwrap();
        if let Some(request) = line.get("request") {
            methods.insert(stream, request.clone());
            continue;
        }
        let bytes = |member: &str| line.get(member).map(|body| body.to_string().into_bytes());
        let request = &methods[&stream];
        let method = request["method"].as_str().unwrap();
        match (bytes("reply"), bytes("notice"), &mut replay) {
            (Some(page), _, None) => {
                let of = |member: &str| request["params"][member].as_str().unwrap().to_owned();
                let harness = of("harness");
                let mut opened = Replay::low(&harness, &harness, &of("session"), &page).moving();
                let agent = opened.rt.state.model.agents[0].id.clone();
                opened
                    .rt
                    .update(|s, _| s.chat_pick(s.windows.first_id(), &agent, level));
                settle(&mut opened.rt, 4);
                replay = Some(opened);
                continue;
            }
            (Some(page), _, Some(replay)) => {
                assert_eq!(method, "session.transcript_page", "{name}");
                replay.page(&page);
            }
            (_, Some(notice), Some(replay)) if method == "session.display_watch" => {
                replay.display(&notice);
            }
            (_, Some(notice), Some(replay)) => {
                assert_eq!(method, "session.transcript_watch", "{name}");
                replay.history(&notice);
            }
            (_, Some(_), None) => panic!("{name} begins before its page"),
            // The other app leaves at the end of the list.
            (None, None, _) => continue,
        }
        let what = format!("event {at} of {name} at {level:?}");
        let replay = replay.as_mut().unwrap();
        let rt = &mut replay.rt;
        let before = rows(rt);
        let seen = watch_for(rt, &what, 40, &mut words);
        // Words appear by the real clock, which 40 frames hardly move here.
        // A stored copy that comes while its last words still appear puts a
        // line in at once: its rows have other names than the ones they take
        // the place of. The one list of Chat Views ends that, and until then
        // each event here waits for the words of the one before.
        let started = std::time::Instant::now();
        while replay.words_appear() {
            assert!(
                started.elapsed().as_secs() < 10,
                "{what}: words still appear"
            );
            std::thread::sleep(std::time::Duration::from_millis(2));
            replay.rt.frame(FRAME);
            words.see(&replay.rt, &what);
        }
        // And for the rows to come to rest: a copy that takes a row's place
        // while the row still glides starts from where it ends.
        let mut still = 0;
        for _ in 0..240 {
            let was = rows(&replay.rt);
            replay.rt.frame(FRAME);
            words.see(&replay.rt, &what);
            still = if rows(&replay.rt) == was {
                still + 1
            } else {
                0
            };
            if still == 5 {
                break;
            }
        }
        assert_eq!(still, 5, "{what}: its rows never came to rest");
        let rt = &mut replay.rt;
        if seen.step > STEP {
            jumps.push(format!(
                "{what} moved {} by {} points in one frame, from {before:?} to {:?}",
                seen.row,
                seen.step,
                rows(rt)
            ));
        }
        pushed += usize::from(seen.way > PUSH);
    }
    jumps.append(&mut words.faults);
    pushed
}

/// The stream of a chat only now put on screen can answer before its newest
/// page. The words it brings wait for the page, so that the chat appears once.
#[test]
fn a_chat_that_opens_during_a_reply_appears_once_and_whole() {
    let mut replay = Replay::opening("broca", "broca", "sample").moving();
    let mut stream = Sender(1);
    replay.display(
        json!({"seq": 1, "ring": "r", "mode": "ordered", "frame": {"kind": "display_gap"}})
            .to_string()
            .as_bytes(),
    );
    stream.0 = 2;
    stream.send(
        &mut replay,
        &[block(0, "text"), word(0, &THOUGHT.repeat(3))],
    );
    for _ in 0..5 {
        replay.rt.frame(FRAME);
    }
    assert!(
        rect_of(&replay.rt, "rows-2").is_none(),
        "the reply stood alone before its page"
    );
    replay.page(&page());
    // The chat waits a moment of the clock for what belongs to its page.
    for _ in 0..100 {
        replay.rt.frame(FRAME);
        if rect_of(&replay.rt, "rows-2").is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let whole = rows(&replay.rt);
    let seen = watch(&mut replay.rt, "opening");
    assert_eq!((seen.step, seen.way), (0., 0.), "{whole:?} moved");
    assert_eq!(
        rows(&replay.rt).into_keys().collect::<Vec<_>>(),
        whole.into_keys().collect::<Vec<_>>()
    );
}

#[test]
fn a_chat_waits_for_its_page_and_only_briefly_for_the_rest() {
    use crate::chat::pane::Opens;
    use alfonso_core::wire::transcript::opening::Opening;
    use std::time::{Duration, Instant};

    let start = Instant::now();
    let at = |ms: u64| start + Duration::from_millis(ms);
    let mut opens = Opens::default();
    assert!(opens.wait(Opening::Page, at(0)).is_some());
    assert!(opens.wait(Opening::Page, at(4_900)).is_some());
    let left = opens.wait(Opening::Rest, at(4_950));
    assert_eq!(left, Some(Duration::from_millis(300)));
    let left = opens.wait(Opening::Rest, at(5_200));
    assert_eq!(left, Some(Duration::from_millis(50)));
    assert_eq!(opens.wait(Opening::Rest, at(5_250)), None);
    // A page that never comes doesn't hide what is there for ever.
    let mut opens = Opens::default();
    assert!(opens.wait(Opening::Page, at(0)).is_some());
    assert_eq!(opens.wait(Opening::Page, at(5_000)), None);
    assert_eq!(Opens::default().wait(Opening::Whole, at(0)), None);
}
