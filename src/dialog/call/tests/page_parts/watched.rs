//! A page whose call is still running, opened as a person opens it, while the
//! call's entry in the chat's list changes: a change that brings nothing for the
//! page leaves it as it is, and the call's end has the detail read once more, which
//! replaces what the View draws in place. The output's newest end stays in sight
//! while the call runs, Copy takes it once, Raw shows the call as the
//! chat holds it, and a control drawn before a reply landed does nothing
//! on the page that replaced it.

use super::*;

const PAGE: &str = "<Rows rows={view.detail.after} />\n\
    <Output streams={view.detail.streams} running={view.detail.running} \
    lines={view.detail.lines} />";

const ROW: &str = "call-page-[0]-0-row-0";

/// The call's detail while it runs, or its final one: a long output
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

fn detail_reads(rt: &Runtime<App>) -> usize {
    let reads = page_reads(rt).into_iter();
    reads
        .filter(|read| matches!(read, Read::Detail(_, call) if call == KEY))
        .count()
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
fn a_running_page_follows_its_end_and_takes_the_final_detail_in_place() {
    let start = json!({"description": "Boot the station"});
    let mut call = message("fieldwork", json!({}), json!([]));
    let Part::Tool { status, .. } = &mut call.parts[0] else {
        unreachable!()
    };
    *status = Some("running".into());
    let mut rt = open_with((900., 560.), call, json!({"detail": true, "start": start}));
    let clipboard = watch_clipboard(&mut rt);
    // Raw shows the call as the chat holds it, before any page read.
    letter(&mut rt, "2");
    letter(&mut rt, "c");
    let raw = copied(&clipboard);
    letter(&mut rt, "1");

    let (document, page) = template(PAGE);
    views(&mut rt, &page);
    template_read(&mut rt, document, page);
    detail(&mut rt, Ok(output("tail line A\n", true, "Boot step")));
    reached(&mut rt, |rt| visible_text(rt, "tail line A"));
    assert!(has_text(&rt, "tail line A\n▌"), "the live end is marked");
    assert!(
        !visible_text(&rt, "Boot step 01"),
        "the live end is followed"
    );
    letter(&mut rt, "c");
    let copy = copied(&clipboard);
    assert_eq!(times(&copy, "tail line A"), 1);
    assert_eq!(times(&copy, "boot 01"), 1, "the output is copied once");
    assert_eq!(times(&copy, "Boot step 30"), 1);

    // The person goes back to the steps and presses one. The command ends
    // before the press comes up: the final detail replaces the page in
    // place, nothing follows its end, and the step drawn before does
    // nothing.
    let scroll = scroller(&rt);
    rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 0.));
    reached(&mut rt, |rt| visible_text(rt, "Boot step 01"));
    let [x, y, w, h] = rect_of(&rt, ROW).expect("the first step");
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(&mut rt, 2);
    assert!(!work_open(&rt));
    assert_eq!(detail_reads(&rt), 1);
    let ended = json!({"description": "Boot the station", "outcome": "success"});
    record(&mut rt, KEY, json!({"start": null, "record": ended}));
    page_stays_until(&mut rt, |rt| detail_reads(rt) == 2);
    detail(
        &mut rt,
        Ok(output("tail line C, stopped\n", false, "Last step")),
    );
    page_stays_until(&mut rt, |rt| visible_text(rt, "Last step 01"));
    let [a, b, w, h] = rect_of(&rt, ROW).expect("the replacing step");
    assert!((a..a + w).contains(&x) && (b..b + h).contains(&y));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(!work_open(&rt), "a step drawn from the older output opened");
    assert!(has_text(&rt, "tail line C, stopped") && !visible_text(&rt, "tail line C"));
    assert!(!has_text(&rt, "▌") && !has_text(&rt, "tail line A"));
    letter(&mut rt, "c");
    let copy = copied(&clipboard);
    assert_eq!(times(&copy, "tail line C, stopped"), 1);
    assert_eq!(times(&copy, "tail line A"), 0);

    // Raw is as it was, and the step drawn for the page as it is now opens.
    letter(&mut rt, "2");
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), raw);
    letter(&mut rt, "1");
    hit(&mut rt, ROW);
    reached(&mut rt, work_open);
    assert_eq!(detail_reads(&rt), 2);
}
