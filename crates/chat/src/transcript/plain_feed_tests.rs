//! The plain feed: a live view whose `mode` is `"plain"` streams a reply's
//! words, reasoning, calls and `say` messages with no block announcements,
//! while an ordered view (explicit, or from an older ordered recording) leaves an
//! unordered reply to its stored row. A view's mode lasts as long as its
//! ring; a change comes with a new ring and its own baseline. The notices
//! here are shaped by the feed's contract, read from their wire form.

use std::time::Duration;

use serde_json::{Value, json};

use super::live_tests::stored;
use super::*;

/// A watch reading notices into a transcript, as the display watch does.
struct Feed {
    seq: WatchSeq,
    transcript: Transcript,
}

impl Feed {
    fn new() -> Self {
        Feed {
            seq: WatchSeq::default(),
            transcript: Transcript {
                activity: Some(Activity::Busy),
                ..Transcript::default()
            },
        }
    }

    /// Reads `notice` from its wire form and applies what the watch admits
    /// of it. Whether anything applied, and whether the watch starts over.
    fn send(&mut self, notice: Value) -> (bool, bool) {
        let Admitted { notice, recover } = self.seq.admit(read(notice));
        let applied = notice.is_some();
        if let Some(notice) = notice {
            self.transcript.apply(Update::Display(notice));
        }
        (applied, recover)
    }

    fn receive(&mut self, body: &[u8]) {
        let admitted = self.seq.receive(body).unwrap();
        assert!(!admitted.recover);
        self.transcript
            .apply(Update::Display(admitted.notice.unwrap()));
    }

    /// What the reply being written shows.
    fn shows(&self) -> Vec<String> {
        self.transcript
            .live
            .as_ref()
            .map_or_else(Vec::new, |live| visible(live, None))
    }
}

fn read(notice: Value) -> Display {
    display(notice.to_string().as_bytes()).unwrap()
}

fn baseline(mode: &str, ring: &str, seq: u64, frame: Value) -> Value {
    json!({"frame": frame, "mode": mode, "ring": ring, "seq": seq})
}

/// A notice of `frames`, numbered from `first` on.
fn batch(mode: &str, ring: &str, first: u64, frames: Vec<Value>) -> Value {
    let last = first + frames.len() as u64 - 1;
    let frames: Vec<Value> = frames
        .into_iter()
        .zip(first..)
        .map(|(frame, seq)| json!({"frame": frame, "seq": seq}))
        .collect();
    json!({"frames": frames, "mode": mode, "ring": ring, "seq": last})
}

fn gap() -> Value {
    json!({"kind": "display_gap"})
}

fn words(message: &str, chunk: &str) -> Value {
    json!({"kind": "display", "messageID": message, "partType": "text", "chunk": chunk,
        "sessionID": "alfonso:head"})
}

fn thinking(message: &str, chunk: &str) -> Value {
    json!({"kind": "display", "messageID": message, "partType": "reasoning", "chunk": chunk,
        "sessionID": "alfonso:head"})
}

fn call(message: &str, call: &str, phase: &str) -> Value {
    json!({"kind": "tool", "messageID": message, "callId": call, "tool": "list_dir",
        "phase": phase, "startedAtMs": 1000, "asOfMs": 1500, "sessionID": "alfonso:head"})
}

fn say(message: &str, call: &str, chunk: &str) -> Value {
    json!({"kind": "display", "messageID": message, "partType": "message", "callId": call,
        "chunk": chunk, "sessionID": "alfonso:head"})
}

/// What a reply shows, piece by piece, with its stored `copy`: each live
/// passage's words, each call and how it stands, and each stored part with
/// its place, when the copy is matched place by place, and its call's live
/// progress.
fn visible(live: &Live, copy: Option<&Message>) -> Vec<String> {
    live.pieces(copy, None, true)
        .list
        .iter()
        .map(|piece| match piece {
            Piece::Live { block, words, .. } => match &block.kind {
                BlockKind::Tool => format!(
                    "call {} {:?}",
                    block.call_id.as_deref().unwrap_or("?"),
                    block.call.as_ref().map(|call| &call.phase)
                ),
                BlockKind::Reasoning => format!("thinking: {words}"),
                BlockKind::Message => format!("say: {words}"),
                _ => format!("words: {words}"),
            },
            Piece::Stored {
                order,
                part,
                progress,
                ..
            } => {
                let what = match part {
                    Part::Text(text) => format!("words: {text}"),
                    Part::Tool { call_id, .. } => format!("call {}", call_id.as_deref().unwrap()),
                    other => format!("{other:?}"),
                };
                format!(
                    "stored at {order:?} {what} {:?}",
                    progress.map(|call| &call.phase)
                )
            }
        })
        .collect()
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|one| (*one).to_owned()).collect()
}

/// A subscriber that didn't ask for ordered frames gets no block numbers.
/// Replay the first batch before either a step end or a stored copy exists.
#[test]
fn live_unordered_subscription_shows_the_recorded_say_before_storage() {
    let request: Value = serde_json::from_slice(fixture_bytes!(
        "phone-reader-say-live-v2/01-session.display_watch.request.json"
    ))
    .unwrap();
    let mut asked = display::display_params("broca", "alfonso:head");
    asked.as_object_mut().unwrap().remove("acceptOrderedFrames");
    assert_eq!(request["params"], asked);
    let mut feed = Feed::new();
    for data in [
        fixture_bytes!("phone-reader-say-live-v2/02-watch-notice.json").as_slice(),
        fixture_bytes!("phone-reader-say-live-v2/03-watch-notice.json").as_slice(),
    ] {
        feed.receive(data);
    }
    assert_eq!(
        feed.shows(),
        strings(&["say: Build passed. <Badge tone=\"success\">1,651 tests</Badge> é"])
    );
}

#[test]
fn live_unordered_subscription_shows_the_recorded_text_before_storage() {
    let mut feed = Feed::new();
    for data in [
        fixture_bytes!("phone-reader-opencode2-live-v1/02-watch-notice.json").as_slice(),
        fixture_bytes!("phone-reader-opencode2-live-v1/03-watch-notice.json").as_slice(),
    ] {
        feed.receive(data);
    }
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: # Repotting a fern\n\nWater it the day before, so the roots slide out whole."
        ])
    );
}

#[test]
fn live_unordered_subscription_shows_intermediate_reasoning_and_calls() {
    let mut feed = Feed::new();
    feed.receive(&serde_json::to_vec(&json!({"seq":1,"frame":gap()})).unwrap());
    for (seq, event) in [
        (2, thinking("m", "Counting ")),
        (3, thinking("m", "rows.")),
        (4, call("m", "c", "running")),
    ] {
        feed.receive(
            &serde_json::to_vec(&json!({"seq":seq,"frames":[{"seq":seq,"frame":event}]})).unwrap(),
        );
        match seq {
            2 => assert_eq!(feed.shows(), strings(&["thinking: Counting "])),
            3 => assert_eq!(feed.shows(), strings(&["thinking: Counting rows."])),
            _ => assert_eq!(
                feed.shows(),
                strings(&["thinking: Counting rows.", "call c Some(Running)"])
            ),
        }
    }
}

/// A plain view's reasoning, words and call show the moment they arrive, in
/// the order they arrived: more of the same kind continues its passage,
/// words after a call begin a passage below it, and the tag a model writes
/// at the reply's start ("§4§ ") never shows.
#[test]
fn a_plain_reply_shows_its_words_and_calls_as_they_arrive() {
    let mut feed = Feed::new();
    assert_eq!(feed.send(baseline("plain", "r1", 1, gap())), (true, false));
    let notice = batch(
        "plain",
        "r1",
        2,
        vec![
            thinking("m1", "Checking the "),
            thinking("m1", "folder."),
            words("m1", "§4§ Listing "),
            words("m1", "it now."),
            call("m1", "c1", "running"),
        ],
    );
    assert_eq!(feed.send(notice), (true, false));
    assert_eq!(
        feed.shows(),
        strings(&[
            "thinking: Checking the folder.",
            "words: Listing it now.",
            "call c1 Some(Running)",
        ])
    );
    let notice = batch(
        "plain",
        "r1",
        7,
        vec![call("m1", "c1", "answered"), words("m1", "Two files.")],
    );
    assert_eq!(feed.send(notice), (true, false));
    assert_eq!(
        feed.shows(),
        strings(&[
            "thinking: Checking the folder.",
            "words: Listing it now.",
            "call c1 Some(Answered)",
            "words: Two files.",
        ])
    );
    assert!(feed.transcript.live.as_ref().unwrap().plain);
}

/// The mode is read beside the ring on every notice, and on a read's
/// reply once its `result` is taken off. A notice that names none is
/// ordered; one that names a mode as null, as anything but a word, or as a
/// word this app doesn't know can't be read at all.
#[test]
fn the_mode_is_read_beside_the_ring_and_an_unknown_one_fails_the_notice() {
    let with = |mode: Option<Value>| {
        let mut notice = batch("plain", "r1", 2, vec![words("m1", "Hi")]);
        match mode {
            Some(mode) => notice["mode"] = mode,
            None => {
                notice.as_object_mut().unwrap().remove("mode");
            }
        }
        display(notice.to_string().as_bytes())
    };
    assert_eq!(with(None).unwrap().mode(), Mode::Ordered);
    assert_eq!(with(Some(json!("ordered"))).unwrap().mode(), Mode::Ordered);
    assert_eq!(with(Some(json!("plain"))).unwrap().mode(), Mode::Plain);
    for unreadable in [json!(null), json!("Plain"), json!("unordered"), json!(1)] {
        assert!(with(Some(unreadable.clone())).is_err(), "{unreadable}");
    }
    assert_eq!(read(baseline("plain", "r1", 1, gap())).mode(), Mode::Plain);
    let expired = json!({"mode": "plain", "ring": "r1", "seq": 3,
        "windowExpired": {"oldestSeq": 3}});
    assert_eq!(read(expired).mode(), Mode::Plain);
    // A read that asks for what came after a number in a ring the chat
    // left is answered with the live view now in force.
    let reply = json!({"result": {"mode": "ordered", "ring": "r2", "seq": 1,
        "windowExpired": {"oldestSeq": 1}}});
    assert_eq!(
        read(reply["result"].clone()),
        Display::Expired(Expiry {
            seq: 1,
            ring: Some("r2".into()),
            mode: Mode::Ordered,
            opens: false,
        })
    );
}

/// On an ordered view, whether it says so or names no mode, a reply the
/// runner doesn't order shows nothing live: its words wait for its stored
/// row, and its call for a stored call to bring up to date.
#[test]
fn an_unordered_reply_on_an_ordered_view_waits_for_its_stored_row() {
    for mode in [Some("ordered"), None] {
        let mut feed = Feed::new();
        let mut opening = baseline("ordered", "r1", 1, gap());
        let mut frames = batch(
            "ordered",
            "r1",
            2,
            vec![
                thinking("m1", "Checking."),
                words("m1", "Listing."),
                call("m1", "c1", "running"),
                say("m1", "s1", "Hello."),
            ],
        );
        if mode.is_none() {
            opening.as_object_mut().unwrap().remove("mode");
            frames.as_object_mut().unwrap().remove("mode");
        }
        assert_eq!(feed.send(opening), (true, false));
        assert_eq!(feed.send(frames), (true, false), "{mode:?}");
        assert!(
            feed.transcript.live.is_none() && feed.transcript.finished.is_empty(),
            "{mode:?}"
        );
    }
}

/// A watch opened again gets the plain view's baseline: the reply's words
/// from their start, its `say` message so far and its running call. They
/// replace what the closed watch showed, count as written before the
/// watch, and the frames after the baseline add to them.
#[test]
fn a_plain_baseline_after_reconnecting_replaces_what_showed() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch("plain", "r1", 2, vec![words("m1", "Hello")]));
    assert_eq!(feed.shows(), strings(&["words: Hello"]));
    // The watch reopens: numbers count again from the new baseline.
    feed.seq = WatchSeq::default();
    let mut opening = baseline(
        "plain",
        "r1",
        9,
        words("m1", "§2§ Hello, I read the notes."),
    );
    opening["tools"] = json!([call("m1", "c1", "running")]);
    opening["messages"] = json!([{"messageID": "m1", "callId": "s1",
        "text": "Starting now.", "frozen": true}]);
    assert_eq!(feed.send(opening), (true, false));
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: Hello, I read the notes.",
            "say: Starting now.",
            "call c1 Some(Running)",
        ])
    );
    let live = feed.transcript.live.as_ref().unwrap();
    for block in &live.blocks {
        assert_eq!(block.before_watch, block.text.len());
    }
    assert!(live.blocks[1].frozen, "the say message lost frames");
    feed.send(batch(
        "plain",
        "r1",
        10,
        vec![say("m1", "s1", " More."), call("m1", "c1", "answered")],
    ));
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: Hello, I read the notes.",
            "say: Starting now.",
            "call c1 Some(Answered)",
        ])
    );
}

/// The person leaves a chat while a reply is being written and comes back.
/// The words and the call stay on screen. A runner whose stream opens with
/// nothing but a gap never repeats them, so they stay after it too, later
/// words stand as a passage of their own, and the stored row then takes the
/// place of all of it.
#[test]
fn a_reply_left_half_written_is_still_there_on_return() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![words("m1", "I read the "), call("m1", "c1", "running")],
    ));
    let left = strings(&["words: I read the ", "call c1 Some(Running)"]);
    feed.transcript.apply(Update::Unwatched);
    assert_eq!(feed.shows(), left, "leaving emptied the reply");
    let live = feed.transcript.live.as_ref().unwrap();
    assert_eq!(
        live.blocks[0].before_watch,
        live.blocks[0].text.len(),
        "words already read would be written out again"
    );

    feed.seq = WatchSeq::default();
    feed.send(baseline("plain", "r2", 1, gap()));
    let kept = |feed: &Feed| visible(&feed.transcript.finished[0], None);
    assert_eq!(kept(&feed), left, "opening the stream emptied the reply");
    feed.send(batch(
        "plain",
        "r2",
        2,
        vec![words("m1", "notes "), words("m1", "again.")],
    ));
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: I read the ",
            "call c1 Some(Running)",
            "words: notes again.",
        ])
    );
    assert!(!feed.transcript.live.as_ref().unwrap().written);

    feed.transcript.apply(Update::Turns(stored(json!([{
        "messageId": "m1", "ordinal": 1, "role": "assistant",
        "parts": [{"type": "text", "text": "I read the old notes again."}]
    }]))));
    // It is the reply being written again, so it stays held until the next
    // one begins, and its stored copy is what shows.
    let live = feed.transcript.live.as_ref().unwrap();
    assert!(live.landed(&feed.transcript.messages, feed.transcript.calls_run()));
    assert!(feed.transcript.finished.is_empty(), "it stands twice");
}

/// A stream opened in the middle of a reply begins with nothing but a gap and
/// then tells the reply from its start, each passage in one piece, before it
/// goes on. Each takes the place of the one kept, so no start stands twice,
/// and the words after them join them.
#[test]
fn a_reply_told_again_from_its_start_takes_the_place_of_what_was_kept() {
    let start = "\u{a7}12\u{a7} The notes say that the studio opens at ten, ";
    let returned = || {
        let mut feed = Feed::new();
        feed.send(baseline("plain", "r1", 1, gap()));
        let shown = vec![
            thinking("m1", "Look at "),
            words("m1", start),
            say("m1", "s1", "I'll "),
        ];
        feed.send(batch("plain", "r1", 2, shown));
        feed.transcript.apply(Update::Unwatched);
        feed.seq = WatchSeq::default();
        feed.send(baseline("plain", "r2", 1, gap()));
        feed
    };
    let mut feed = returned();
    let whole = format!("{start}on every day");
    let told = vec![
        thinking("m1", "Look at the notes."),
        words("m1", &whole),
        say("m1", "s1", "I'll write"),
    ];
    feed.send(batch("plain", "r2", 2, told));
    let live = feed.transcript.live.as_ref().unwrap();
    assert!(!live.written && feed.transcript.finished.is_empty());
    for block in &live.blocks {
        assert_eq!(block.before_watch, block.text.len(), "typed again");
    }
    feed.send(batch("plain", "r2", 5, vec![say("m1", "s1", " to Zoe.")]));
    let whole = [
        "thinking: Look at the notes.",
        "words: The notes say that the studio opens at ten, on every day",
        "say: I'll write to Zoe.",
    ];
    assert_eq!(feed.shows(), strings(&whole));

    // Told again in two pieces, the first shorter than what was kept.
    let mut feed = returned();
    let (first, rest) = start.split_at(start.len() - 5);
    let pieces = vec![words("m1", first), words("m1", &format!("{rest}daily."))];
    feed.send(batch("plain", "r2", 2, pieces));
    let shown = feed.shows();
    assert!(
        shown.contains(&"words: The notes say that the studio opens at ten, daily.".to_owned()),
        "{shown:?}"
    );

    // A stream that only goes on may begin with the word the reply began with.
    let mut feed = returned();
    feed.send(batch("plain", "r2", 2, vec![words("m1", "The rest.")]));
    let shown = feed.shows();
    assert!(shown.contains(&"words: The notes say that the studio opens at ten, ".to_owned()));
    assert!(shown.contains(&"words: The rest.".to_owned()), "{shown:?}");
}

/// A chat is opened again after the next reply began: the stream's opening
/// doesn't name the last reply, and its stored copy comes a moment later. Its
/// words stay in between, also when the next reply begins with the same word,
/// and go after the grace if no copy ever comes, even within the turn.
#[test]
fn a_reply_kept_on_return_waits_for_its_stored_copy_when_the_next_begins() {
    let returned = || {
        let mut feed = Feed::new();
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch(
            "plain",
            "r1",
            2,
            vec![words("m1", "I read the notes.")],
        ));
        feed.transcript.apply(Update::Unwatched);
        feed.seq = WatchSeq::default();
        feed.send(baseline("plain", "r2", 1, gap()));
        feed.send(batch("plain", "r2", 2, vec![words("m2", "I ")]));
        feed.send(batch("plain", "r2", 3, vec![words("m2", "go on.")]));
        feed
    };
    let feed = returned();
    let kept = &feed.transcript.finished[0];
    assert_eq!(visible(kept, None), strings(&["words: I read the notes."]));
    assert_eq!(feed.shows(), strings(&["words: I go on."]));

    let due = kept.unmatched_at(&[], true).expect("its copy is due");
    assert!(!kept.unmatched(&[], true, due - Duration::from_millis(1)));
    assert!(kept.unmatched(&[], true, due));

    let mut feed = returned();
    feed.send(batch("plain", "r2", 4, vec![words("m1", " Done.")]));
    let named = &feed.transcript.finished[0];
    assert_eq!(named.unmatched_at(&[], true), None, "the stream names it");
}

/// A call was running when the person left, and its end was told to nobody.
/// Once the next reply has begun, the stored copy stands in place of what was
/// kept, or the call would run on in the chat until the turn ends.
#[test]
fn a_call_that_ended_while_away_stops_once_the_next_reply_begins() {
    let mut feed = Feed::new();
    feed.transcript.apply(Update::Activity(Activity::Busy));
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![words("m1", "I look."), call("m1", "c1", "running")],
    ));
    feed.transcript.apply(Update::Turns(stored(json!([{
        "messageId": "m1", "ordinal": 1, "role": "assistant",
        "parts": [{"type": "text", "text": "I look."},
            {"type": "tool", "tool": "bash", "callId": "c1", "startedAtMs": 1}]
    }]))));
    feed.transcript.apply(Update::Unwatched);
    feed.seq = WatchSeq::default();
    feed.send(baseline("plain", "r2", 1, gap()));
    assert_eq!(feed.transcript.finished.len(), 1, "the call may still run");
    feed.send(batch("plain", "r2", 2, vec![words("m2", "It is ")]));
    assert!(feed.transcript.finished.is_empty(), "the call runs on");
    assert_eq!(feed.shows(), strings(&["words: It is "]));
}

/// A runner that restarted writes its reply again under a new id. The first
/// words of it take the place of the ones kept, which would otherwise stand
/// above the same sentence. A reply the stream went on with is no such
/// leftover, and waits for its stored row beside the next one.
#[test]
fn a_reply_written_again_under_a_new_id_replaces_the_words_kept() {
    let returned = || {
        let mut feed = Feed::new();
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch("plain", "r1", 2, vec![words("m1", "I read the ")]));
        feed.transcript.apply(Update::Unwatched);
        feed.seq = WatchSeq::default();
        feed.send(baseline("plain", "r2", 1, gap()));
        assert_eq!(feed.transcript.finished.len(), 1);
        feed
    };
    let mut feed = returned();
    feed.send(batch(
        "plain",
        "r2",
        2,
        vec![words("m2", "I read the notes.")],
    ));
    assert_eq!(feed.shows(), strings(&["words: I read the notes."]));
    assert!(feed.transcript.finished.is_empty(), "it stands twice");

    let mut feed = returned();
    feed.send(batch("plain", "r2", 2, vec![words("m1", "notes.")]));
    feed.send(batch("plain", "r2", 3, vec![words("m2", "Next.")]));
    assert_eq!(
        visible(&feed.transcript.finished[0], None),
        strings(&["words: I read the ", "words: notes."])
    );
}

/// A stream that opens with the reply's words from their start replaces the
/// words kept, and a `say` message it lists the start kept of it. A running
/// call it leaves out stays.
#[test]
fn a_reply_the_stream_brings_again_replaces_the_words_kept_and_loses_no_call() {
    let opened = |frame: Value| {
        let mut feed = Feed::new();
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch(
            "plain",
            "r1",
            2,
            vec![
                words("m1", "I read "),
                call("m1", "c1", "running"),
                say("m1", "s1", "Look"),
            ],
        ));
        feed.transcript.apply(Update::Unwatched);
        feed.seq = WatchSeq::default();
        let mut opening = baseline("plain", "r2", 1, frame);
        opening["messages"] = json!([{"messageID": "m1", "callId": "s1", "text": "Look here."}]);
        feed.send(opening);
        feed.send(batch("plain", "r2", 2, vec![say("m1", "s1", " Now.")]));
        feed
    };
    let feed = opened(words("m1", "I read the notes."));
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: I read the notes.",
            "say: Look here. Now.",
            "call c1 Some(Running)",
        ])
    );
    assert!(feed.transcript.finished.is_empty());
    let feed = opened(gap());
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: I read ",
            "call c1 Some(Running)",
            "say: Look here. Now.",
        ])
    );
    assert!(feed.transcript.finished.is_empty(), "it stands twice");
}

/// A reply stored while the chat was left stands once, as its stored row.
/// One left longer than [`LIVE_KEPT`] ago goes when the chat is opened: its
/// stored row may be older than the rows held.
#[test]
fn a_reply_finished_while_away_or_left_long_ago_is_not_kept() {
    let writing = || {
        let mut feed = Feed::new();
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch("plain", "r1", 2, vec![words("m1", "Half of")]));
        feed.transcript.apply(Update::Unwatched);
        feed
    };
    let mut feed = writing();
    feed.transcript.apply(Update::Turns(stored(json!([{
        "messageId": "m1", "ordinal": 1, "role": "assistant",
        "parts": [{"type": "text", "text": "Half of it is done."}]
    }]))));
    assert!(feed.transcript.live.is_none(), "it stands twice");

    let mut feed = writing();
    let left = feed.transcript.left_at.unwrap();
    feed.transcript.drop_old_live(left + LIVE_KEPT);
    assert!(feed.transcript.live.is_some());
    feed.transcript
        .drop_old_live(left + LIVE_KEPT + Duration::from_secs(1));
    assert!(feed.transcript.live.is_none());
}

/// A chat whose mode changes gets a new ring, and each change starts over
/// from the new view's baseline: what the plain view showed is retired
/// when an ordered view opens, and what the ordered one showed when a
/// plain one opens again. A late notice of a ring left behind changes
/// nothing, in either mode.
#[test]
fn a_mode_change_starts_over_on_its_new_ring_and_late_notices_change_nothing() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "plain-1", 1, gap()));
    feed.send(batch(
        "plain",
        "plain-1",
        2,
        vec![words("m1", "Plain words.")],
    ));
    assert_eq!(feed.shows(), strings(&["words: Plain words."]));
    // Plain to ordered.
    assert_eq!(
        feed.send(baseline("ordered", "ordered-2", 1, gap())),
        (true, false)
    );
    assert!(feed.transcript.live.is_none() && feed.transcript.finished.is_empty());
    let late = batch("plain", "plain-1", 3, vec![words("m1", " Late.")]);
    assert_eq!(feed.send(late), (false, false));
    assert!(feed.transcript.live.is_none());
    let ordered = batch(
        "ordered",
        "ordered-2",
        2,
        vec![
            words("m2", "Unordered words."),
            json!({"kind": "block", "messageID": "m3", "order": 0, "blockKind": "text"}),
            json!({"kind": "display", "messageID": "m3", "order": 0, "partType": "text",
                "chunk": "Ordered words."}),
        ],
    );
    assert_eq!(feed.send(ordered), (true, false));
    assert_eq!(feed.transcript.live.as_ref().unwrap().message_id, "m3");
    assert!(!feed.transcript.live.as_ref().unwrap().plain);
    assert_eq!(feed.shows(), strings(&["words: Ordered words."]));
    assert!(feed.transcript.finished.is_empty(), "m2 showed");
    // Ordered to plain.
    assert_eq!(
        feed.send(baseline("plain", "plain-3", 1, gap())),
        (true, false)
    );
    assert!(feed.transcript.live.is_none() && feed.transcript.finished.is_empty());
    let late = json!({"frames": [{"frame": {"kind": "display", "messageID": "m3", "order": 0,
        "partType": "text", "chunk": " Late."}, "seq": 5}],
        "mode": "ordered", "ring": "ordered-2", "seq": 5});
    assert_eq!(feed.send(late), (false, false));
    feed.send(batch(
        "plain",
        "plain-3",
        2,
        vec![words("m4", "Plain again.")],
    ));
    assert_eq!(feed.shows(), strings(&["words: Plain again."]));
    assert!(feed.transcript.finished.is_empty());
}

/// A ring keeps one mode for its life, so a notice of the ring followed
/// naming the other mode contradicts it: nothing of it applies, nothing is
/// read anew in the other mode, and the watch starts over.
#[test]
fn a_notice_contradicting_its_rings_mode_starts_the_watch_over() {
    let contradictions = [
        batch("ordered", "r1", 3, vec![words("m1", " Ordered?")]),
        baseline("ordered", "r1", 3, words("m1", "Ordered?")),
        json!({"mode": "ordered", "ring": "r1", "seq": 3, "windowExpired": {"oldestSeq": 3}}),
    ];
    for contradiction in contradictions {
        let mut feed = Feed::new();
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch("plain", "r1", 2, vec![words("m1", "Plain.")]));
        assert_eq!(
            feed.send(contradiction.clone()),
            (false, true),
            "{contradiction}"
        );
        assert_eq!(feed.shows(), strings(&["words: Plain."]), "{contradiction}");
    }
    // The same the other way round.
    let mut feed = Feed::new();
    feed.send(baseline("ordered", "r1", 1, gap()));
    assert_eq!(
        feed.send(batch("plain", "r1", 2, vec![words("m1", "Plain?")])),
        (false, true)
    );
    assert!(feed.transcript.live.is_none());
}

/// A gap, or a numbered `windowExpired` within the stream, drops the words
/// the plain view showed and keeps every saved row. What arrives after it,
/// of the same reply too, shows at once as new passages, and a reply
/// begun after it shows as usual.
#[test]
fn a_gap_or_expiry_on_the_plain_view_drops_live_words_but_keeps_saved_rows() {
    let saved = stored(
        json!([{"messageId": "m0", "ordinal": 1, "role": "assistant",
        "parts": [{"type": "text", "text": "Saved earlier."}]}]),
    );
    for loss in [
        batch("plain", "r1", 3, vec![gap()]),
        json!({"mode": "plain", "ring": "r1", "seq": 3, "windowExpired": {"oldestSeq": 3}}),
    ] {
        let mut feed = Feed::new();
        feed.transcript.messages = saved.clone();
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch("plain", "r1", 2, vec![words("m1", "Cut ")]));
        assert_eq!(feed.send(loss.clone()), (true, false), "{loss}");
        assert!(feed.transcript.live.is_none(), "{loss}");
        assert_eq!(feed.transcript.messages, saved, "{loss}");
        feed.send(batch(
            "plain",
            "r1",
            4,
            vec![words("m1", "short."), call("m1", "c1", "running")],
        ));
        assert_eq!(
            feed.shows(),
            strings(&["words: short.", "call c1 Some(Running)"]),
            "{loss}"
        );
        feed.send(batch("plain", "r1", 6, vec![words("m2", "Next reply.")]));
        assert_eq!(feed.shows(), strings(&["words: Next reply."]), "{loss}");
        assert_eq!(
            visible(&feed.transcript.finished[0], None),
            strings(&["words: short.", "call c1 Some(Running)"]),
            "{loss}"
        );
        assert_eq!(feed.transcript.messages, saved, "{loss}");
    }
}

/// A plain gap drops the reasoning and words shown so far, and words of
/// the same reply after it start a new passage at a place never given
/// before, so nothing shown of the old one is taken for it. The call
/// stays with its progress, and Chat Views sending it again after the gap
/// updates the same card. The `say` message stays as the correct start it
/// is and grows no more, Chat Views' frozen state changes nothing of it,
/// and its withdrawal still takes it away.
#[test]
fn a_plain_gap_keeps_calls_and_say_starts_and_shows_later_words_afresh() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![
            thinking("m1", "Thinking."),
            words("m1", "Before "),
            call("m1", "c1", "running"),
            say("m1", "s1", "Said so "),
            words("m1", "the gap"),
        ],
    ));
    let started = feed.transcript.live.as_ref().unwrap().blocks[2]
        .call
        .as_ref()
        .unwrap()
        .received;
    feed.send(batch("plain", "r1", 7, vec![gap()]));
    assert_eq!(
        feed.shows(),
        strings(&["call c1 Some(Running)", "say: Said so "])
    );
    // After a gap Chat Views sends the running call again, then the `say`
    // message's frozen state, then the reply's new words, in that order.
    feed.send(batch(
        "plain",
        "r1",
        8,
        vec![
            call("m1", "c1", "running"),
            json!({"kind": "message", "messageID": "m1", "callId": "s1", "frozen": true}),
            words("m1", "After"),
            words("m1", " the gap."),
        ],
    ));
    // Words of the frozen message, were any sent, would not join its start.
    feed.send(batch("plain", "r1", 12, vec![say("m1", "s1", "far.")]));
    assert_eq!(
        feed.shows(),
        strings(&[
            "call c1 Some(Running)",
            "say: Said so ",
            "words: After the gap.",
        ])
    );
    let live = feed.transcript.live.as_ref().unwrap();
    let orders: Vec<u64> = live.blocks.iter().map(|block| block.order).collect();
    assert_eq!(orders, [2, 3, 5], "a place given before was given again");
    assert!(live.blocks[1].frozen);
    assert_eq!(
        live.calls().count(),
        1,
        "the call sent again drew a second card"
    );
    assert!(
        live.blocks[0].call.as_ref().unwrap().received >= started,
        "the call's progress went"
    );
    feed.send(batch(
        "plain",
        "r1",
        13,
        vec![json!({"kind": "message", "messageID": "m1", "callId": "s1",
            "withdrawn": true})],
    ));
    assert_eq!(
        feed.shows(),
        strings(&["call c1 Some(Running)", "words: After the gap."])
    );
}

/// A numbered `windowExpired` within the plain stream lost one frame, and
/// Chat Views sends neither the calls nor the `say` state again: the words
/// go, the `say` message stops growing, and the running call stays with
/// its progress, as does a stored call's. Later frames reach the call and
/// the reply as before.
#[test]
fn an_expiry_during_a_plain_call_keeps_the_call_and_freezes_the_say_start() {
    let mut feed = Feed::new();
    feed.transcript.messages = stored(json!([{"messageId": "m0", "ordinal": 1,
        "role": "assistant", "parts": [{"type": "tool", "tool": "list_dir", "callId": "c0"}]}]));
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![
            call("m0", "c0", "running"),
            words("m1", "Running it."),
            call("m1", "c1", "running"),
            say("m1", "s1", "Hello"),
        ],
    ));
    let expired = json!({"mode": "plain", "ring": "r1", "seq": 6,
        "windowExpired": {"oldestSeq": 6}});
    assert_eq!(feed.send(expired), (true, false));
    assert_eq!(
        feed.shows(),
        strings(&["call c1 Some(Running)", "say: Hello"])
    );
    let stored_progress = &feed.transcript.finished[0];
    assert_eq!(stored_progress.message_id, "m0");
    assert_eq!(stored_progress.progress[0].phase, Phase::Running);
    let running = feed.transcript.live.as_ref().unwrap().blocks[0]
        .call
        .clone()
        .unwrap();
    assert_eq!(running.ran_ms, Some(500), "the call's progress went");
    feed.send(batch(
        "plain",
        "r1",
        7,
        vec![
            say("m1", "s1", " there."),
            call("m1", "c1", "answered"),
            words("m1", "Done."),
            call("m0", "c0", "answered"),
        ],
    ));
    assert_eq!(
        feed.shows(),
        strings(&["call c1 Some(Answered)", "say: Hello", "words: Done."])
    );
    assert_eq!(
        feed.transcript.finished[0].progress[0].phase,
        Phase::Answered
    );
}

/// A numbered `windowExpired` that opens the plain view stands for a
/// baseline too large to send. What the view showed before goes, and since
/// nothing names the reply being written, no unsaved content shows, even
/// once its stored row arrives, until a reply is marked complete; stored
/// calls take their progress meanwhile, and the watch reads on. The next
/// reply then streams. A baseline also ends the wait.
#[test]
fn an_oversized_plain_opening_shows_nothing_unsaved_until_a_reply_ends() {
    let opening = || {
        json!({"mode": "plain", "ring": "r2", "seq": 1,
        "windowExpired": {"oldestSeq": 1}})
    };
    let reopened = || {
        let mut feed = Feed::new();
        feed.transcript.messages = stored(json!([{"messageId": "m0", "ordinal": 1,
            "role": "assistant",
            "parts": [{"type": "tool", "tool": "list_dir", "callId": "c0"}]}]));
        feed.send(baseline("plain", "r1", 1, gap()));
        feed.send(batch("plain", "r1", 2, vec![words("m1", "Old ring.")]));
        feed.seq = WatchSeq::default();
        assert_eq!(feed.send(opening()), (true, false));
        assert!(feed.transcript.live.is_none() && feed.transcript.finished.is_empty());
        let suffix = batch(
            "plain",
            "r2",
            2,
            vec![
                words("m2", "the rest of it."),
                say("m2", "s2", "said"),
                call("m2", "c2", "running"),
                call("m0", "c0", "running"),
            ],
        );
        assert_eq!(feed.send(suffix), (true, false));
        assert!(feed.transcript.live.is_none());
        assert_eq!(feed.transcript.finished.len(), 1);
        assert_eq!(feed.transcript.finished[0].message_id, "m0");
        assert_eq!(feed.transcript.finished[0].progress[0].call_id, "c0");
        assert!(feed.transcript.finished[0].blocks.is_empty());
        feed
    };
    // The end comes before any later words.
    let mut feed = reopened();
    feed.send(batch(
        "plain",
        "r2",
        6,
        vec![json!({"kind": "display_end"}), words("m3", "Next reply.")],
    ));
    assert_eq!(feed.shows(), strings(&["words: Next reply."]));
    // The stored row arrives before the end: the reply stays its row.
    let mut feed = reopened();
    let mut rows = feed.transcript.messages.clone();
    rows.extend(stored(json!([{"messageId": "m2", "ordinal": 2,
        "role": "assistant", "parts": [{"type": "text", "text": "All of it."}]}])));
    feed.transcript.messages = rows;
    feed.send(batch("plain", "r2", 6, vec![words("m2", " More.")]));
    assert!(feed.transcript.live.is_none());
    feed.send(batch(
        "plain",
        "r2",
        7,
        vec![
            json!({"kind": "display_end"}),
            words("m2", " Late."),
            words("m3", "Next reply."),
        ],
    ));
    assert_eq!(feed.transcript.live.as_ref().unwrap().message_id, "m3");
    assert_eq!(feed.shows(), strings(&["words: Next reply."]));
    assert!(
        feed.transcript
            .finished
            .iter()
            .all(|live| live.message_id != "m2")
    );
    // A baseline says where the stream stands.
    let mut feed = reopened();
    assert_eq!(
        feed.send(baseline("plain", "r2", 6, words("m2", "All of it."))),
        (true, false)
    );
    feed.send(batch("plain", "r2", 7, vec![words("m2", " More.")]));
    assert_eq!(feed.shows(), strings(&["words: All of it. More."]));
}

/// The plain feed places nothing, so a notice of it that does contradicts
/// its mode and is refused whole, a valid start of it included: a block
/// announced, a reply renamed, content, a call or a `say` state naming an
/// order, or a baseline listing blocks or calls or `say` messages with an
/// order. A refused mode isn't repeated in the error.
#[test]
fn a_plain_notice_that_places_anything_is_refused_whole() {
    let ordered = |mut frame: Value| {
        frame["order"] = json!(0);
        frame
    };
    let frames = [
        json!({"kind": "block", "messageID": "m1", "order": 0, "blockKind": "text"}),
        json!({"kind": "rekey", "liveID": "live-1", "messageID": "m1"}),
        ordered(words("m1", "Placed.")),
        ordered(thinking("m1", "Placed.")),
        ordered(call("m1", "c1", "running")),
        ordered(say("m1", "s1", "Placed.")),
        json!({"kind": "message", "messageID": "m1", "callId": "s1", "order": 0,
            "frozen": true}),
    ];
    for frame in frames {
        let notice = batch("plain", "r1", 2, vec![words("m1", "Fine."), frame.clone()]);
        assert!(display(notice.to_string().as_bytes()).is_err(), "{frame}");
        let mut same = notice.clone();
        same["mode"] = json!("ordered");
        assert!(display(same.to_string().as_bytes()).is_ok(), "{frame}");
    }
    let opening = || baseline("plain", "r1", 1, words("m1", "Fine."));
    let mut with_blocks = opening();
    with_blocks["blocks"] = json!([{"messageID": "m1", "order": 0, "blockKind": "text",
        "text": "Placed."}]);
    let mut with_tool = opening();
    with_tool["tools"] = json!([
        call("m1", "c0", "running"),
        ordered(call("m1", "c1", "running"))
    ]);
    let mut with_say = opening();
    with_say["messages"] = json!([{"messageID": "m1", "callId": "s1", "text": "Placed.",
        "order": 0}]);
    let placed_frame = baseline("plain", "r1", 1, ordered(words("m1", "Placed.")));
    for notice in [with_blocks, with_tool, with_say, placed_frame] {
        assert!(display(notice.to_string().as_bytes()).is_err(), "{notice}");
    }
    assert!(display(opening().to_string().as_bytes()).is_ok());
    let mut secret = opening();
    secret["mode"] = json!("private words 3f9a");
    let error = display(secret.to_string().as_bytes()).unwrap_err();
    assert!(!error.contains("3f9a"), "{error}");
}

/// The ordered feed's gap is as it was: every live block goes, and a
/// block placed past a lost one shows nothing until the reply is stored.
#[test]
fn an_ordered_gap_still_drops_every_live_block() {
    let mut feed = Feed::new();
    feed.send(baseline("ordered", "r1", 1, gap()));
    feed.send(batch(
        "ordered",
        "r1",
        2,
        vec![
            json!({"kind": "block", "messageID": "m1", "order": 0, "blockKind": "message",
                "callId": "s1"}),
            json!({"kind": "display", "messageID": "m1", "order": 0, "partType": "message",
                "callId": "s1", "chunk": "Said."}),
            json!({"kind": "block", "messageID": "m1", "order": 1, "blockKind": "tool",
                "callId": "c1", "tool": "list_dir"}),
            ordered_call("m1", 1, "c1", "running"),
        ],
    ));
    assert_eq!(
        feed.shows(),
        strings(&["say: Said.", "call c1 Some(Running)"])
    );
    feed.send(batch("ordered", "r1", 6, vec![gap()]));
    assert!(feed.transcript.live.is_none() && feed.transcript.finished.is_empty());
    feed.send(batch(
        "ordered",
        "r1",
        7,
        vec![
            json!({"kind": "block", "messageID": "m1", "order": 2, "blockKind": "text"}),
            json!({"kind": "display", "messageID": "m1", "order": 2, "partType": "text",
                "chunk": "After."}),
            ordered_call("m1", 1, "c1", "answered"),
        ],
    ));
    assert!(feed.transcript.live.is_none() && feed.transcript.finished.is_empty());
}

fn ordered_call(message: &str, order: u64, id: &str, phase: &str) -> Value {
    let mut frame = call(message, id, phase);
    frame["order"] = json!(order);
    frame
}

/// A running call Chat Views sends again updates its one card and never
/// runs an ended call again; once stored, the row shows the call with the
/// stream's progress until the row ends it, and then stands alone.
#[test]
fn a_plain_call_sent_again_updates_one_card_and_hands_over_to_its_row() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![call("m1", "c1", "running"), call("m1", "c1", "running")],
    ));
    assert_eq!(feed.shows(), strings(&["call c1 Some(Running)"]));
    let row = |ended: bool| {
        let mut tool = json!({"type": "tool", "tool": "list_dir", "callId": "c1"});
        if ended {
            tool["finishedAtMs"] = json!(2000);
        }
        stored(
            json!([{"messageId": "m1", "ordinal": 1, "role": "assistant",
            "parts": [tool]}]),
        )
    };
    feed.transcript.messages = row(false);
    feed.send(batch(
        "plain",
        "r1",
        4,
        vec![call("m1", "c1", "answered"), call("m1", "c1", "running")],
    ));
    let live = feed.transcript.live.as_ref().unwrap();
    assert_eq!(live.calls().count(), 1);
    assert_eq!(
        visible(live, Some(&feed.transcript.messages[0])),
        strings(&["stored at None call c1 Some(Answered)"])
    );
    feed.transcript.messages = row(true);
    let live = feed.transcript.live.as_ref().unwrap();
    assert_eq!(
        visible(live, Some(&feed.transcript.messages[0])),
        strings(&["stored at None call c1 None"])
    );
    assert!(live.landed(&feed.transcript.messages, true));
}

/// A plain reply hands over to its stored row whole, its call keeping the
/// stream's progress until the row ends it. The row's own places say
/// nothing about the order the reply's pieces arrived in, so they are
/// never matched to it. Once the row stands for the reply, a late frame of
/// it never draws it a second time.
#[test]
fn a_plain_reply_hands_over_to_its_stored_row_whole_and_once() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![words("m1", "Looking."), call("m1", "c1", "running")],
    ));
    let row = |ended: bool| {
        let mut tool = json!({"type": "tool", "tool": "list_dir", "callId": "c1", "order": 0});
        if ended {
            tool["finishedAtMs"] = json!(2000);
        }
        stored(
            json!([{"messageId": "m1", "ordinal": 1, "role": "assistant",
            "parts": [tool, {"type": "text", "text": "Looking.", "order": 1}]}]),
        )
    };
    feed.transcript.messages = row(false);
    let live = feed.transcript.live.as_ref().unwrap();
    assert_eq!(
        visible(live, Some(&feed.transcript.messages[0])),
        strings(&[
            "stored at None call c1 Some(Running)",
            "stored at None words: Looking. None",
        ])
    );
    feed.send(batch("plain", "r1", 4, vec![call("m1", "c1", "answered")]));
    let live = feed.transcript.live.as_ref().unwrap();
    assert_eq!(
        visible(live, Some(&feed.transcript.messages[0]))[0],
        "stored at None call c1 Some(Answered)"
    );
    assert!(!live.landed(&feed.transcript.messages, true));
    feed.transcript.messages = row(true);
    assert!(
        feed.transcript
            .live
            .as_ref()
            .unwrap()
            .landed(&feed.transcript.messages, true)
    );
    // The next reply moves the stored one aside, where it is let go; a
    // late frame of the stored one neither shows it again nor moves the
    // next one aside.
    feed.send(batch("plain", "r1", 5, vec![words("m2", "Next.")]));
    assert!(feed.transcript.finished.is_empty());
    feed.send(batch(
        "plain",
        "r1",
        6,
        vec![words("m1", " Late."), call("m1", "c1", "running")],
    ));
    assert!(feed.transcript.finished.is_empty());
    assert_eq!(feed.transcript.live.as_ref().unwrap().message_id, "m2");
    assert_eq!(feed.shows(), strings(&["words: Next."]));
}

/// Content goes to its own reply and its own call only: words of a reply
/// moved aside still join it, a call of the same id in another reply is
/// that reply's, and a `say` message's state applies only to its own
/// message, and not at all when its call is shown in two replies and the
/// frame names neither.
#[test]
fn plain_content_never_crosses_replies_or_calls() {
    let mut feed = Feed::new();
    feed.send(baseline("plain", "r1", 1, gap()));
    feed.send(batch(
        "plain",
        "r1",
        2,
        vec![
            words("m1", "First."),
            call("m1", "c1", "running"),
            say("m1", "s1", "Said once."),
            words("m2", "Second."),
            call("m2", "c1", "answered"),
            words("m1", " More."),
            say("m2", "s1", "Said twice."),
            json!({"kind": "message", "callId": "s1", "withdrawn": true}),
            json!({"kind": "message", "messageID": "m2", "callId": "s1", "frozen": true}),
            say("m2", "s1", " Lost."),
        ],
    ));
    let first = &feed.transcript.finished[0];
    assert_eq!(first.message_id, "m1");
    assert_eq!(
        visible(first, None),
        strings(&[
            "words: First.",
            "call c1 Some(Running)",
            "say: Said once.",
            "words:  More.",
        ])
    );
    assert_eq!(
        feed.shows(),
        strings(&[
            "words: Second.",
            "call c1 Some(Answered)",
            "say: Said twice."
        ])
    );
}
