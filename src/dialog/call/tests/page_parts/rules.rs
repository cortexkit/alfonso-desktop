//! The dialog's own rules for a page with newer parts: which page is drawn
//! over a built-in view, which facts are left out, the words the dialog
//! gives counts and gaps, and how a ready slot holds its content.

use super::*;

fn glob_input() -> Value {
    json!({"pattern": "**/*.rs", "path": "/work/station"})
}

fn has_exact(rt: &Runtime<App>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|el| !el.exiting && el.text.as_deref() == Some(text))
}

/// The built-in view of a call is drawn.
fn built(rt: &Runtime<App>) -> bool {
    has_key(rt, "call-view")
}

/// Answers the page reads with a template of `source`, and waits until
/// none is due.
fn land_reads(rt: &mut Runtime<App>, source: &str, record: Value, value: Value) {
    let (document, digest) = template(source);
    views(rt, &digest);
    template_read(rt, document, digest);
    records(rt, record);
    detail(rt, Ok(value));
    reached(rt, |rt| !opened(rt).reads.reading_page());
    settle(rt, 3);
}

#[test]
fn a_page_with_a_newer_part_is_drawn_over_a_built_in_view_and_an_older_one_is_not() {
    for (tool, source, page) in [
        (
            "glob",
            "<Facts>\n<Fact label=\"Swept\" value=\"Twelve files\" />\n</Facts>",
            true,
        ),
        ("glob", "<ToolText text=\"An older page\" />", false),
        // A Fact anywhere but in Facts can't be drawn, so the page falls
        // back whole to the call's own view.
        (
            "glob",
            "<Fact label=\"Swept\" value=\"Twelve files\" />",
            false,
        ),
        (
            "fieldwork",
            "<Fact label=\"Swept\" value=\"Twelve files\" />",
            false,
        ),
    ] {
        let mut rt = open((1180., 900.), message(tool, glob_input(), json!([])));
        land_reads(&mut rt, source, json!({}), json!({}));
        assert_eq!(page_drawn(&rt), page, "{tool}: {source}");
        assert_eq!(built(&rt), !page, "{tool}: {source}");
        assert_eq!(has_text(&rt, "Twelve files"), page, "{tool}: {source}");
        assert!(!has_text(&rt, "An older page"));
    }
}

#[test]
fn facts_leave_out_empty_values_and_only_the_dialog_titles_own_words() {
    let source = "<CardHeader title=\"Station report\" subtitle=\"Station sweep\" />\n\
        <Facts>\n<Fact label=\"Pattern\" value={Text(input.pattern)} />\n\
        <Fact label=\"Named again\" value={Text(input.pattern)} detail=\"the pattern the sweep used\" />\n\
        <Fact label=\"Name\" value=\"glob\" />\n<Fact label=\"Place\" value=\"station\" />\n\
        <Fact label=\"Header\" value=\"Station sweep\" />\n<Fact label=\"Card\" value=\"Station report\" />\n\
        <Fact label=\"Note\" value=\"\" />\n</Facts>";
    let mut rt = open((1180., 900.), message("glob", glob_input(), json!([])));
    let clipboard = watch_clipboard(&mut rt);
    land(&mut rt, source, json!({}));
    // The dialog's title is the pattern; the tool's name, the built-in
    // view's subtitle and the page's own heading and subtitle are kept.
    for kept in ["Named again", "Name", "Place", "Header", "Card"] {
        assert!(has_exact(&rt, kept), "{kept} was left out");
    }
    assert!(has_exact(&rt, "the pattern the sweep used"));
    assert!(!has_exact(&rt, "Pattern") && !has_exact(&rt, "Note"));
    letter(&mut rt, "c");
    assert_eq!(
        copied(&clipboard),
        "Station report\nStation sweep\nNamed again: **/*.rs · the pattern the sweep used\n\
         Name: glob\nPlace: station\nHeader: Station sweep\nCard: Station report"
    );

    // With no title, nothing repeats it.
    rt.update(|s, _| {
        active_mut(s, crate::state::FIRST)
            .unwrap()
            .heading
            .title
            .clear()
    });
    reached(&mut rt, |rt| has_exact(rt, "Pattern"));
}

#[test]
fn a_page_whose_every_block_is_left_out_says_so_with_nothing_to_copy() {
    let empty = "<Facts>\n<Fact label=\"Note\" value=\"\" />\n<Fact label=\"Pattern\" value={Text(input.pattern)} />\n</Facts>";
    let mut rt = open((1180., 900.), message("glob", glob_input(), json!([])));
    let clipboard = watch_clipboard(&mut rt);
    land(&mut rt, empty, json!({}));
    assert!(has_exact(&rt, "No details to show."));
    assert!(!built(&rt), "the built-in view stood in for the page");
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), "unchanged");

    let mixed = "<Facts>\n<Fact label=\"Note\" value=\"\" />\n</Facts>\n<ToolText text=\"Swept the station.\" />";
    let mut rt = open((1180., 900.), message("glob", glob_input(), json!([])));
    let clipboard = watch_clipboard(&mut rt);
    let (document, digest) = template(mixed);
    views(&mut rt, &digest);
    template_read(&mut rt, document, digest);
    records(&mut rt, json!({}));
    detail(&mut rt, Ok(json!({})));
    reached(&mut rt, |rt| has_exact(rt, "Swept the station."));
    // The left-out block takes no room and leaves no card or line.
    assert!(!has_key(&rt, "call-page-[0]") && !has_exact(&rt, "No details to show."));
    assert!(!built(&rt));
    letter(&mut rt, "c");
    assert_eq!(copied(&clipboard), "Swept the station.");
}

#[test]
fn counts_and_gaps_say_only_what_the_page_gave() {
    let source = "<Output streams={view.detail.a} />\n\
        <Output streams={view.detail.b} lines={1} bytes={1} exitCode={0} />\n\
        <Output streams={view.detail.c} />\n<Output streams={view.detail.d} />\n\
        <Matches groups={view.detail.groups} shown={1} />\n\
        <Matches groups={view.detail.groups} total={4} />";
    let stream = |gap: Value| {
        let mut stream = json!({"name": "out", "start": "first\n", "end": "last\n"});
        stream
            .as_object_mut()
            .unwrap()
            .extend(gap.as_object().unwrap().clone());
        json!([stream])
    };
    let value = json!({
        "a": stream(json!({})),
        "b": stream(json!({"omittedLines": 1, "omittedBytes": 1})),
        "c": stream(json!({"omittedLines": 0, "omittedBytes": 0})),
        "d": [],
        "groups": [{"title": "src/send.rs", "lines": [{"n": 12, "text": "send(sent)"}]}],
    });
    let mut rt = open((1180., 1400.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, source, value);
    assert!(has_exact(&rt, "Output omitted"));
    assert!(has_exact(&rt, "1 line · 1 byte omitted"));
    assert!(has_text(&rt, "1 line · 1 byte · Exit 0"));
    assert!(
        !has_key(&rt, "call-page-[2]-1-0-gap"),
        "a gap of nothing was drawn"
    );
    assert!(has_exact(&rt, "No output is held for this call."));
    assert!(has_exact(&rt, "1 match shown"));
    assert!(has_exact(&rt, "4 matches found"));
}

const SLOTS: &str = "<Slot width=\"fill\" needs={view.record}>\n<Facts>\n<Fact label=\"Station\" value=\"North\" />\n\
    <Fact label=\"Gauge\" value=\"Clear\" />\n<Fact label=\"Tide\" value=\"Low\" />\n\
    <Fact label=\"Wind\" value=\"Steady\" />\n</Facts>\n</Slot>\n\
    <Slot width=\"fill\" needs={view.record}>\n<ToolText text={view.detail.long} />\n</Slot>\n\
    <Slot width=\"fill\" needs={view.record}>\n<Rows rows={view.detail.rows} />\n</Slot>";

fn slot_detail() -> Value {
    let rows: Vec<Value> = (1..=20)
        .map(|n| json!({"label": format!("Station {n:02}")}))
        .chain([json!({"label": "Open the held sends", "open": WORK})])
        .collect();
    json!({"long": "The tide gauge read clear all night. ".repeat(60), "rows": rows})
}

#[test]
fn a_ready_slot_on_a_page_holds_its_whole_content_and_its_last_control_works() {
    let mut rt = open((900., 600.), message("fieldwork", json!({}), json!([])));
    land(&mut rt, SLOTS, slot_detail());
    // Neither the newer facts nor the older long text are cut to the
    // slot's placeholder lines.
    let facts = rect_of(&rt, "call-slot-[0]").unwrap();
    assert!(facts[3] > 4. * 30., "{facts:?}");
    assert!(has_exact(&rt, "Steady"));
    let words = rect_of(&rt, "call-slot-[1]").unwrap();
    assert!(words[3] > 10. * 18., "{words:?}");
    let last = "call-page-[2, 0]-0-row-20";
    let scroll = scroller(&rt);
    rt.update(move |_, tx| tx.scroll_to_instant(scroll, 0., 100_000.));
    reached(&mut rt, |rt| visible_text(rt, "Open the held sends"));
    hit(&mut rt, last);
    reached(&mut rt, work_open);
    press(&mut rt, Key::Escape);
    reached(&mut rt, |rt| has_key(rt, last));
    rt.update(move |_, tx| tx.focus(last, false));
    press_return(&mut rt, false);
    reached(&mut rt, work_open);
}

#[test]
fn a_waiting_slot_still_keeps_its_fixed_line() {
    let mut rt = open((900., 600.), message("fieldwork", json!({}), json!([])));
    land_reads(&mut rt, SLOTS, Value::Null, slot_detail());
    for at in 0..3 {
        let slot = rect_of(&rt, &format!("call-slot-[{at}]")).expect("a waiting slot");
        assert_eq!(slot[3], 18., "slot {at}");
    }
    assert!(!has_text(&rt, "Station 01") && !has_exact(&rt, "Steady"));
}
