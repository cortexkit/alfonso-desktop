//! A page whose call is still running, opened as a person opens it, with
//! everything after its first reads coming through the chat's live watch:
//! each notice asks for the read it names, and the reply replaces what the
//! View draws in place. The output's newest end stays in sight while the
//! call runs, Copy takes the newest output once, Raw shows the call as the
//! chat holds it, and a control drawn before a reply landed does nothing
//! on the page that replaced it.

use super::*;

const PAGE: &str = "<Rows rows={view.detail.after ?? view.live.after} />\n\
    <Output streams={view.detail.streams ?? view.live.streams} \
    running={view.live.running ?? false} lines={view.detail.lines ?? view.live.lines} />";

const ROW: &str = "call-page-[0]-0-row-0";

/// What the call has written so far, or its final detail: a long output
/// whose end is `end`, and the steps it lists above it, each opening the
/// work item.
fn output(end: &str, running: bool, step: &str) -> Value {
    let start: String = (1..=60).map(|n| format!("boot {n:02}\n")).collect();
    let after: Vec<Value> = (1..=30)
        .map(|n| json!({"label": format!("{step} {n:02}"), "open": WORK}))
        .collect();
    json!({
        "running": running,
        "lines": 400,
        "streams": [{"name": "out", "start": start, "end": end,
                     "omittedLines": 300, "omittedBytes": 9000}],
        "after": after,
    })
}

fn live(seq: u64, end: &str, step: &str) -> Value {
    let mut live = output(end, true, step);
    live["seq"] = json!(seq);
    json!({"result": {"live": live}})
}

fn is_records(read: &Read) -> bool {
    matches!(read, Read::Records(_, calls) if calls == &[KEY])
}

fn is_detail(read: &Read) -> bool {
    matches!(read, Read::Detail(_, call) if call == KEY)
}

fn count(rt: &Runtime<App>, kind: fn(&Read) -> bool) -> usize {
    page_reads(rt).iter().filter(|read| kind(read)).count()
}

/// Plays `frame` into the open call's live watch.
fn hear(rt: &mut Runtime<App>, frame: Value) {
    rt.update(move |s, _| {
        let chat = active_mut(s, crate::state::FIRST)
            .unwrap()
            .chat
            .clone()
            .unwrap();
        let number = s.data.call_live.number(&chat).expect("the call's watch");
        s.data
            .call_live
            .heard(&chat, number, &serde_json::to_vec(&frame).unwrap());
    });
}

fn watching(rt: &Runtime<App>) -> bool {
    let chat = opened(rt).chat.clone().unwrap();
    rt.state.data.call_live.watching(&chat)
}

/// Waits, frame by frame, until `done`; at every frame the page stays
/// drawn: nothing reads over what it shows.
fn page_stays_until(rt: &mut Runtime<App>, done: impl Fn(&Runtime<App>) -> bool) {
    let end = Instant::now() + Duration::from_secs(2);
    loop {
        assert!(page_drawn(rt), "the page went away");
        assert!(
            !has_text(rt, "Reading the view…"),
            "a read stood over the page"
        );
        if done(rt) {
            return;
        }
        assert!(
            Instant::now() < end,
            "the window did not reach the expected state"
        );
        settle(rt, 1);
        std::thread::sleep(Duration::from_millis(3));
    }
}

/// How many times `text` stands in `copy`.
fn times(copy: &str, text: &str) -> usize {
    copy.matches(text).count()
}

#[test]
fn a_running_page_takes_each_watched_reply_in_place_follows_its_end_and_copies_the_newest() {
    let mut rt = open((900., 560.), message("fieldwork", json!({}), json!([])));
    rt.update(|s, _| s.data.call_live.recorded = Some(Vec::new()));
    let clipboard = watch_clipboard(&mut rt);
    // Raw shows the call as the chat holds it, before any page read.
    letter(&mut rt, "2");
    letter(&mut rt, "c");
    let raw = copied(&clipboard);
    letter(&mut rt, "1");

    let (document, page) = template(PAGE);
    views(&mut rt, &page);
    template_read(&mut rt, document, page);
    answer(
        &mut rt,
        is_records,
        Ok(json!({"result": {"calls": {KEY: {"detail": false,
            "start": {"description": "Boot the station"}}}, "loadingWindowMs": 5000}})),
    );
    answer(
        &mut rt,
        is_detail,
        Ok(live(1, "tail line A\n", "Boot step")),
    );
    reached(&mut rt, |rt| {
        visible_text(rt, "tail line A") && watching(rt)
    });
    assert!(has_text(&rt, "tail line A\n▌"), "the live end is marked");
    assert!(
        !visible_text(&rt, "Boot step 01"),
        "the live end is followed"
    );
    letter(&mut rt, "c");
    assert_eq!(times(&copied(&clipboard), "tail line A"), 1);

    // Newer output arrives through the watch; the page keeps what it shows
    // until the reply lands, then shows only the newest output, its end in
    // sight.
    hear(&mut rt, json!({"callKey": KEY, "liveSeq": 2}));
    page_stays_until(&mut rt, |rt| count(rt, is_detail) == 2);
    answer(
        &mut rt,
        is_detail,
        Ok(live(2, "tail line B, distinct\n", "Count step")),
    );
    page_stays_until(&mut rt, |rt| visible_text(rt, "tail line B, distinct"));
    assert!(!has_text(&rt, "tail line A"), "snapshots are never joined");
    assert!(
        !visible_text(&rt, "Count step 01"),
        "the newest end stays in sight"
    );
    letter(&mut rt, "c");
    let copy = copied(&clipboard);
    assert_eq!(times(&copy, "tail line B, distinct"), 1);
    assert_eq!(times(&copy, "tail line A"), 0);
    assert_eq!(times(&copy, "boot 01"), 1, "the output is copied once");
    assert_eq!(times(&copy, "Count step 30"), 1);

    // The person goes back to the steps and presses one. The command ends
    // before the press comes up: the final detail replaces the page in
    // place, nothing follows its end, and the step drawn before does
    // nothing.
    let scroll = scroller(&rt);
    rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 0.));
    reached(&mut rt, |rt| visible_text(rt, "Count step 01"));
    let [x, y, w, h] = rect_of(&rt, ROW).expect("the first step");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    assert!(!work_open(&rt));
    hear(&mut rt, json!({"callKeys": [KEY]}));
    page_stays_until(&mut rt, |rt| {
        count(rt, is_records) == 2 && count(rt, is_detail) == 3
    });
    answer(
        &mut rt,
        is_records,
        Ok(json!({"result": {"calls": {KEY: {"detail": true,
            "record": {"description": "Boot the station", "outcome": "success"}}},
            "loadingWindowMs": 5000}})),
    );
    answer(
        &mut rt,
        is_detail,
        Ok(json!({"result": {"detail": output("tail line C, stopped\n", false, "Last step")}})),
    );
    page_stays_until(&mut rt, |rt| {
        visible_text(rt, "Last step 01") && !watching(rt)
    });
    let [a, b, w, h] = rect_of(&rt, ROW).expect("the replacing step");
    assert!((a..a + w).contains(&x) && (b..b + h).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(!work_open(&rt), "a step drawn from the older output opened");
    assert!(has_text(&rt, "tail line C, stopped") && !visible_text(&rt, "tail line C"));
    assert!(!has_text(&rt, "▌") && !has_text(&rt, "tail line B"));
    letter(&mut rt, "c");
    let copy = copied(&clipboard);
    assert_eq!(times(&copy, "tail line C, stopped"), 1);
    assert_eq!(times(&copy, "tail line B"), 0);

    // Raw is as it was, and the step drawn for the page as it is now opens.
    letter(&mut rt, "2");
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), raw);
    letter(&mut rt, "1");
    hit(&mut rt, ROW);
    reached(&mut rt, work_open);
    assert_eq!((count(&rt, is_records), count(&rt, is_detail)), (2, 3));
}
