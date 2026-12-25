//! A page as its reads arrive: the View waits for every page read before
//! drawing anything, then draws the page or falls back; a running output
//! follows its own end; and pictures are read once each, at most eight,
//! only while the View shows them.

use super::*;
use alfonso_core::wire::Op;

/// The thumbnail reads the window sent, by digest, in order.
fn thumb_reads(rt: &Runtime<App>) -> Vec<String> {
    crate::panes::device_approvals::calls::requests(rt)
        .into_iter()
        .filter(|(op, _)| *op == Op::OccipitalMedia)
        .map(|(_, body)| body["params"]["sha256"].as_str().unwrap().to_owned())
        .collect()
}

fn record_thumbs(rt: &mut Runtime<App>) {
    rt.update(|s, _| s.computer_calls = Some(Default::default()));
}

fn digest(n: u8) -> String {
    format!("{n:02x}").repeat(32)
}

fn picture(n: u8) -> Value {
    json!({"type": "file", "mime": "image/png", "byteCount": 4800,
           "sha256": digest(n), "width": 320, "height": 240})
}

const LIVE: &str = "<Output streams={view.detail.streams} running={view.detail.running} lines={view.detail.lines} />\n\
    <Rows rows={view.detail.after} />";

fn live_detail(end: &str, running: bool) -> Value {
    let start: String = (1..=60).map(|n| format!("boot {n:02}\n")).collect();
    let after: Vec<Value> = (1..=30)
        .map(|n| json!({"label": format!("Later step {n:02}")}))
        .collect();
    json!({
        "running": running,
        "lines": 400,
        "streams": [{"name": "out", "start": start, "end": end,
                     "omittedLines": 300, "omittedBytes": 9000}],
        "after": after,
    })
}

#[test]
fn a_running_output_follows_its_own_end_as_new_detail_replaces_it() {
    let mut rt = open((900., 560.), message("fieldwork", json!({}), json!([])));
    let clipboard = watch_clipboard(&mut rt);
    land(&mut rt, LIVE, live_detail("tail line A\n", true));
    reached(&mut rt, |rt| visible_text(rt, "tail line A"));
    assert!(has_text(&rt, "tail line A\n▌"), "the live end is marked");
    // The output's end is kept in sight, not the end of the dialog.
    assert!(!visible_text(&rt, "Later step 30"));
    let asked = page_reads(&rt).len();
    letter(&mut rt, "c");
    assert!(copied(&clipboard).contains("300 lines · 9000 bytes omitted\ntail line A\n"));

    accept_detail(&mut rt, live_detail("tail line B, distinct\n", true));
    reached(&mut rt, |rt| visible_text(rt, "tail line B, distinct"));
    assert!(!has_text(&rt, "tail line A"));
    assert!(has_text(&rt, "300 lines · 9000 bytes omitted"));
    assert!(!visible_text(&rt, "Later step 30"));
    letter(&mut rt, "c");
    let copy = copied(&clipboard);
    assert!(copy.contains("300 lines · 9000 bytes omitted\ntail line B, distinct\n"));
    assert!(
        copy.ends_with("Later step 30"),
        "the following block is copied after"
    );

    // Once the command stops, a new end isn't followed.
    let scroll = scroller(&rt);
    rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 0.));
    reached(&mut rt, |rt| visible_text(rt, "boot 01"));
    accept_detail(&mut rt, live_detail("tail line C, stopped\n", false));
    settle(&mut rt, 4);
    assert!(has_text(&rt, "tail line C, stopped") && !has_text(&rt, "▌"));
    assert!(visible_text(&rt, "boot 01") && !visible_text(&rt, "tail line C"));
    assert_eq!(page_reads(&rt).len(), asked, "the output asked for a read");

    // Stepping away leaves nothing following and reads nothing for it.
    accept_detail(&mut rt, live_detail("tail line D\n", true));
    press(&mut rt, Key::Right);
    reached(&mut rt, |rt| has_text(rt, "Next done."));
    settle(&mut rt, 4);
    assert_eq!(page_reads(&rt).len(), asked);
}

const DUE: &str = "<State kind={view.detail.state} text={view.detail.words} />\n\
    <Rows rows={view.detail.rows} />\n<Picture media={view.detail.picture} />";

fn due_detail(words: &str) -> Value {
    json!({
        "state": "ended",
        "words": words,
        "rows": [{"label": "Open the held sends", "open": WORK}],
        "picture": digest(1),
    })
}

/// How many times each page read was asked: views, template, records,
/// detail.
fn asked(rt: &Runtime<App>) -> [usize; 4] {
    let mut counts = [0; 4];
    for read in page_reads(rt) {
        counts[match read {
            Read::Views(..) => 0,
            Read::Template(_) => 1,
            Read::Records(..) => 2,
            Read::Detail(..) => 3,
        }] += 1;
    }
    counts
}

/// Nothing is drawn, copied, opened or read while page reads are due.
fn waiting(rt: &mut Runtime<App>, clipboard: &rune::clipboard::MemoryClipboard) {
    settle(rt, 3);
    assert_eq!(selected(rt), Tab::View);
    assert!(!built_or_page(rt), "something stood in for the page");
    letter(rt, "c");
    assert_eq!(copied(clipboard), "unchanged");
    assert!(thumb_reads(rt).is_empty());
}

fn built_or_page(rt: &Runtime<App>) -> bool {
    page_drawn(rt) || has_key(rt, "call-view")
}

fn glob_with_picture() -> Message {
    message(
        "glob",
        json!({"pattern": "**/*.rs", "path": "/work/station"}),
        json!([picture(1)]),
    )
}

#[test]
fn a_pinned_built_in_call_waits_for_late_detail_then_draws_its_page() {
    let mut rt = open((1180., 900.), glob_with_picture());
    record_thumbs(&mut rt);
    let clipboard = watch_clipboard(&mut rt);
    waiting(&mut rt, &clipboard);
    let (document, page) = template(DUE);
    views(&mut rt, &page);
    waiting(&mut rt, &clipboard);
    template_read(&mut rt, document, page);
    records(&mut rt, json!({}));
    waiting(&mut rt, &clipboard);

    detail(&mut rt, Ok(due_detail("Swept twelve files")));
    reached(&mut rt, |rt| has_text(rt, "Swept twelve files"));
    assert!(!has_key(&rt, "call-view"));
    letter(&mut rt, "c");
    assert_eq!(
        copied(&clipboard),
        "Swept twelve files\nOpen the held sends\nPicture · PNG · 320 × 240 · 4.7 KB"
    );
    assert!(has_text(&rt, "PNG · 320 × 240 · 4.7 KB"));
    reached(&mut rt, |rt| thumb_reads(rt) == [digest(1)]);
    settle(&mut rt, 4);
    assert_eq!(asked(&rt), [1, 1, 1, 1], "a page read was asked again");

    // An accepted later detail replaces the page; its controls are new.
    accept_detail(&mut rt, due_detail("Swept thirteen files"));
    reached(&mut rt, |rt| has_text(rt, "Swept thirteen files"));
    letter(&mut rt, "c");
    assert!(copied(&clipboard).starts_with("Swept thirteen files\n"));
    hit(&mut rt, "call-page-[1]-0-row-0");
    reached(&mut rt, work_open);
    assert_eq!(asked(&rt), [1, 1, 1, 1]);
    assert_eq!(thumb_reads(&rt), [digest(1)]);
}

#[test]
fn a_detail_that_fails_settles_on_the_built_in_view_without_asking_again() {
    let mut rt = open((1180., 900.), glob_with_picture());
    record_thumbs(&mut rt);
    let clipboard = watch_clipboard(&mut rt);
    let (document, page) = template(DUE);
    views(&mut rt, &page);
    template_read(&mut rt, document, page);
    records(&mut rt, json!({}));
    waiting(&mut rt, &clipboard);
    detail(&mut rt, Err("The view could not be read.".into()));
    reached(&mut rt, |rt| has_key(rt, "call-view"));
    assert!(!page_drawn(&rt));
    settle(&mut rt, 6);
    assert!(has_key(&rt, "call-view") && !opened(&rt).reads.reading_page());
    assert_eq!(asked(&rt), [1, 1, 1, 1]);
    assert!(
        thumb_reads(&rt).is_empty(),
        "a picture of a page not drawn was read"
    );
}

#[test]
fn an_exact_reply_with_an_earlier_tool_keeps_pictures_on_the_selected_call() {
    let mut rt = window_with_message((1180., 900.), message("fieldwork", json!({}), json!([])));
    record_thumbs(&mut rt);
    hit(&mut rt, FIRST);
    let exact = serde_json::from_value(json!({
        "messageId":"dialog-step", "ordinal":7, "role":"assistant", "parts":[
            {"type":"tool","tool":"fieldwork","status":"completed","callKey":"ck_before",
             "schemaPin":PIN,"input":{},"content":"Earlier.","media":[picture(1)]},
            {"type":"tool","tool":"fieldwork","status":"completed","callKey":KEY,
             "schemaPin":PIN,"input":{},"content":"Done.","media":[picture(2)]}
        ]
    }))
    .unwrap();
    land_whole(
        &mut rt,
        Ok(ExactMessage {
            message: exact,
            unavailable: None,
        }),
    );
    let (document, page) = template(&format!(
        "<Picture media=\"{}\" />\n<Picture media=\"{}\" />",
        digest(1),
        digest(2)
    ));
    views(&mut rt, &page);
    template_read(&mut rt, document, page);
    records(&mut rt, json!({}));
    detail(&mut rt, Ok(json!({})));
    reached(&mut rt, |rt| !thumb_reads(rt).is_empty());
    settle(&mut rt, 3);
    assert_eq!(
        thumb_reads(&rt),
        [digest(2)],
        "only ck_page returned this image"
    );
    assert!(has_text(&rt, "Picture unavailable."));
    assert!(has_key(&rt, "call-page-[1]-0-image"));
    assert!(!has_key(&rt, "call-page-[0]-0-image"));
}

#[test]
fn page_pictures_are_read_once_each_eight_at_most_and_only_while_shown() {
    let mut media: Vec<Value> = (0..10).map(picture).collect();
    media
        .push(json!({"type": "file", "mime": "text/plain", "byteCount": 12, "sha256": digest(50)}));
    let mut source: String = (0..10)
        .map(|n| format!("<Picture media=\"{}\" />\n", digest(n)))
        .collect();
    source.push_str(&format!("<Picture media=\"{}\" />\n", digest(0)));
    source.push_str(&format!("<Picture media=\"{}\" />\n", digest(50)));
    source.push_str("<Picture media=\"img_1\" />\n");
    source.push_str(&format!("<Picture media=\"{}\" />\n", digest(60)));
    let mut rt = open(
        (1180., 900.),
        message("fieldwork", json!({}), Value::Array(media)),
    );
    record_thumbs(&mut rt);
    // On another tab the page is read but not looked at: no picture is.
    letter(&mut rt, "2");
    let (document, page) = template(&source);
    views(&mut rt, &page);
    template_read(&mut rt, document, page);
    records(&mut rt, json!({}));
    detail(&mut rt, Ok(json!({})));
    reached(&mut rt, |rt| !opened(rt).reads.reading_page());
    settle(&mut rt, 4);
    assert!(thumb_reads(&rt).is_empty());

    letter(&mut rt, "1");
    reached(&mut rt, |rt| thumb_reads(rt).len() == 8);
    settle(&mut rt, 4);
    let mut read = thumb_reads(&rt);
    read.sort();
    assert_eq!(
        read,
        (0..8).map(digest).collect::<Vec<_>>(),
        "each of the first eight pictures is read once"
    );
    assert!(has_text(&rt, "2 pictures not shown."));
    // A file that isn't a picture, a name that isn't a digest and a digest
    // the call didn't return are never read.
    let unavailable = rt
        .elements()
        .iter()
        .filter(|el| el.text.as_deref() == Some("Picture unavailable."))
        .count();
    assert_eq!(unavailable, 3);
    assert!(
        has_key(&rt, "call-page-[10]-0-image"),
        "a repeat draws again"
    );

    press(&mut rt, Key::Escape);
    settle(&mut rt, 4);
    assert_eq!(thumb_reads(&rt).len(), 8);
    assert!(thumbs_due(&rt.state, crate::state::FIRST).is_empty());
}
