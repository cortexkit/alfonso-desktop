//! The reader's window: the line that marks where the run starts, in the
//! chat and among the steps, the step picked first, the side it shares
//! with Delegated work, the view history keeps, and what it reads. Every
//! execution, message, step and id here is made up.

use std::time::Instant;

use alfonso_core::history::Shown as Reading;
use alfonso_core::model::clock_seconds;
use alfonso_core::panes::work_side::{SELECTED_RUN, SideTab};

use super::*;
use crate::dialog::run_transcript::{Found, PANE};
use crate::panes::analytics::runs_scenes::{
    MODULE_AT, ModuleRun, answer_wakes, feed_module_step, module_chat, module_message,
    module_prompt, module_session, open_module_run, open_module_run_in,
};
use crate::panes::step_log::head_key;
use crate::screen_tests::top_of;

/// The window with the reader of the run `run` open over its detail, the
/// side on `tab`, once the reader has found its run.
fn module_window(run: ModuleRun, tab: SideTab) -> Runtime<App> {
    let mut rt = window_of(SIZE);
    rt.update(move |s, _| {
        s.work_side.tab = tab;
        open_module_run(s, &run);
        // Set once the window shows Analytics: a read of older history is
        // then kept for the test to answer.
        s.set_retention_clock(Instant::now());
    });
    until_found(&mut rt);
    rt
}

/// Draws frames until the reader has found its run and shows its chat.
fn until_found(rt: &mut Runtime<App>) {
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if reader(rt).is_some_and(|opened| matches!(opened.found, Found::At(_)))
            && rect_of(rt, "run-transcript-reader").is_some()
        {
            break;
        }
    }
    settle(rt, 4);
    assert!(
        reader(rt).is_some_and(|opened| matches!(opened.found, Found::At(_))),
        "the reader found its run"
    );
}

#[test]
fn transcript_scope_change_stops_step_reads_before_the_reader_closes() {
    use super::super::steps_in_sight;
    use alfonso_core::wire::analytics::computers::Computers;

    let mut rt = module_window(second_turn(), SideTab::Steps);
    let chat = reader(&rt).unwrap().target.chat.clone();
    assert_eq!(steps_in_sight(&rt.state, FIRST), Some(chat));
    rt.update(|s, _| {
        assert!(s.data.analytics.set_computers(Computers::All));
        assert_eq!(steps_in_sight(s, FIRST), None);
        assert!(s.data.analytics.set_computers(Computers::This));
        assert_eq!(steps_in_sight(s, FIRST), None);
    });
}

/// A standalone run of the module's two-turn session, opened at its
/// second answer.
fn second_turn() -> ModuleRun {
    ModuleRun {
        job: false,
        started: Some(MODULE_AT + 10_000),
        anchor: "summary-m5",
        messages: module_session(),
        earlier: false,
    }
}

/// A run of a long session whose execution names no start, so its line
/// reads "Selected run" alone.
fn long_session() -> ModuleRun {
    ModuleRun {
        started: None,
        ..second_turn()
    }
}

/// The row of the reader's chat that shows message `message`.
pub(super) fn row_of(rt: &Runtime<App>, message: &str) -> String {
    let opened = reader(rt).expect("the reader is open");
    rt.state
        .chat_of(FIRST, PANE, &opened.subject)
        .and_then(|chat| chat.row_for(message))
        .unwrap_or_else(|| panic!("a row shows {message}"))
        .to_owned()
}

/// Whether a line reading exactly `words` is drawn at the top of the
/// element keyed `key`, inside it or right over it.
pub(super) fn line_over(rt: &Runtime<App>, words: &str, key: &str) -> bool {
    let Some([x, y, w, _]) = rect_of(rt, key) else {
        return false;
    };
    live_elements(rt)
        .iter()
        .filter(|element| element.text.as_deref() == Some(words))
        .any(|element| {
            let [lx, ly, lw, lh] = element.rect;
            lx >= x && lx + lw <= x + w && ly >= y - 40. && ly + lh <= y + 40.
        })
}

/// Whether `words` are drawn in sight in the reader's chat, left of the
/// side when the side is open.
fn in_chat(rt: &Runtime<App>, words: &str) -> bool {
    let side = rect_of(rt, "work-side").map_or(f32::MAX, |[x, ..]| x);
    live_elements(rt).iter().any(|element| {
        element.text.as_deref() == Some(words)
            && element.visible[3] > 0.
            && element.rect[0] + element.rect[2] <= side
    })
}

/// Draws frames until `done` holds, for at most a second.
fn wait_for(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(done(rt), "waited for {what}");
}

/// The step picked in the window's list beside the reader.
pub(super) fn picked(rt: &Runtime<App>, window: Option<&str>) -> Option<String> {
    let chat = reader_in(rt, window)?.target.chat.clone();
    rt.state
        .windows
        .get(window)
        .panes
        .step_log
        .picked(PANE, &chat)
        .map(str::to_owned)
}

fn reader_in<'a>(rt: &'a Runtime<App>, window: Option<&str>) -> Option<&'a super::super::Opened> {
    super::super::opened(&rt.state, window)
}

/// The message the Step reader on top of the window opened on.
pub(super) fn step_on_top(rt: &Runtime<App>) -> Option<String> {
    match (*rt.state.windows.get(FIRST).dialog).as_ref()?.reading()? {
        Reading::Step(step) => Some(step.origin),
        _ => None,
    }
}

fn press_letter(rt: &mut Runtime<App>, letter: &str) {
    press(rt, Pressed::Text(letter.into()));
}

#[test]
fn a_run_of_its_own_names_its_start_and_its_steps_open_on_its_prompt() {
    let mut rt = module_window(second_turn(), SideTab::Steps);
    let opened = reader(&rt).unwrap();
    assert_eq!(opened.target.message, "summary-m5");
    assert_eq!(opened.paired.as_deref(), Some("summary-m4"));
    let zone = rt.state.zone();
    let started = clock_seconds(MODULE_AT + 10_000, zone);
    let day = zone
        .at(MODULE_AT + 10_000)
        .expect("a time in the zone")
        .format("%-d %b, %H:%M:%S")
        .to_string();
    // The chat's line names the run's start; the header names its day too.
    let prompt = row_of(&rt, "summary-m4");
    let said = format!("{SELECTED_RUN} \u{b7} {started}");
    assert!(
        line_over(&rt, &said, &prompt),
        "the line stands over the prompt"
    );
    assert!(in_sight(&rt, &said), "the first display shows the line");
    assert!(shows(&rt, &format!("Run transcript \u{b7} {day}")));
    // The steps' line names no time, and stands over the prompt's step.
    assert!(line_over(&rt, SELECTED_RUN, &head_key(PANE, "summary-m4")));
    assert_eq!(picked(&rt, None).as_deref(), Some("summary-m4"));
    // Every step names who sent it.
    let module = alfonso_core::module_names::label("magic-context");
    for sender in ["System", "Model", module] {
        assert!(shows(&rt, sender), "a step from {sender}");
    }
    assert!(!shows(&rt, "You"), "a module's prompt is not the person's");
    // The prompt's card says when it was sent as its step does.
    assert!(in_chat(&rt, &started), "the prompt's time to the second");
    // A session of one day: its steps start right under the caption, with
    // no line naming the day.
    let caption = top_of(&rt, "WHOLE SESSION").expect("the steps' caption");
    let [_, first, _, _] = rect_of(&rt, &head_key(PANE, "summary-m1")).expect("the first step");
    assert!(first - caption < 40., "the steps start under their caption");
    let now = rt.state.fleet_model().now;
    let day = alfonso_core::panes::room::day(MODULE_AT, now, zone);
    assert!(!shows(&rt, &day), "no line names the only day");
    // The first Return opens the prompt the steps picked.
    press(&mut rt, Pressed::Enter);
    assert_eq!(step_on_top(&rt).as_deref(), Some("summary-m4"));
}

#[test]
fn a_job_member_or_an_unknown_start_names_no_time() {
    for (job, started) in [(true, Some(MODULE_AT + 10_000)), (false, None)] {
        let mut run = second_turn();
        run.job = job;
        run.started = started;
        let rt = module_window(run, SideTab::Details);
        let prompt = row_of(&rt, "summary-m4");
        assert!(line_over(&rt, SELECTED_RUN, &prompt), "job {job}");
        assert!(shows(&rt, "Run transcript"), "job {job}");
        let (tokens, time) = if job {
            ("Tokens \u{b7} whole job", "Time \u{b7} whole job")
        } else {
            ("Tokens \u{b7} selected run", "Time")
        };
        let captions: Vec<String> = live_elements(&rt)
            .into_iter()
            .filter_map(|element| element.text)
            .collect();
        for caption in [tokens, time] {
            assert!(
                captions
                    .iter()
                    .any(|text| text.eq_ignore_ascii_case(caption)),
                "job {job}: {caption} in {captions:?}"
            );
        }
    }
}

/// A call-only reply, as Model Runner records one: a call and no words.
fn call(id: &str, ordinal: u64, at: i64) -> Value {
    let mut message = module_message(id, ordinal, "assistant", at, &[]);
    message["parts"] = json!([{"type": "tool", "tool": "bash", "status": "completed",
        "arguments": {"command": format!("echo {id}"), "description": format!("Echo {id}")}}]);
    message
}

fn tool_result(id: &str, ordinal: u64) -> Value {
    json!({"messageId": id, "ordinal": ordinal, "role": "tool", "parts": []})
}

#[test]
fn a_prompt_before_a_call_only_reply_takes_the_line_and_the_first_pick() {
    let messages = vec![
        module_message("c1", 1, "system", 0, &["Keep only confirmed facts."]),
        module_prompt("c2", 2, 1_000, "Check each candidate fact."),
        call("c3", 3, 2_000),
        tool_result("c4", 4),
        module_message("c5", 5, "assistant", 3_000, &["Checked."]),
    ];
    let mut rt = module_window(
        ModuleRun {
            anchor: "c3",
            messages,
            ..second_turn()
        },
        SideTab::Steps,
    );
    let opened = reader(&rt).unwrap();
    // The run's own reply keeps the row it is drawn in.
    assert_eq!(opened.found, Found::At(row_of(&rt, "c3")));
    assert_eq!(opened.paired.as_deref(), Some("c2"));
    assert!(line_over(&rt, SELECTED_RUN, &head_key(PANE, "c2")));
    assert_eq!(picked(&rt, None).as_deref(), Some("c2"));
    press(&mut rt, Pressed::Enter);
    assert_eq!(step_on_top(&rt).as_deref(), Some("c2"));
    press(&mut rt, Pressed::Escape);
    // The reply's own step opens the reply itself.
    press_on(&mut rt, &head_key(PANE, "c3"));
    assert_eq!(step_on_top(&rt).as_deref(), Some("c3"));
}

/// The runs whose reply nothing proves it answers: the line, the row it
/// is drawn in and the first pick all stay with the reply. The cases are a
/// call-only reply after the system's instructions, a gap in the
/// numbers, a prompt with no number, a tool's result before the reply,
/// and a prompt whose row the transcript leaves out.
#[test]
fn a_reply_no_input_is_proven_to_precede_keeps_the_line_and_the_pick() {
    let mut unnumbered = module_prompt("n3", 3, 1_000, "Check each candidate fact.");
    unnumbered.as_object_mut().unwrap().remove("ordinal");
    let cases: [(&str, Vec<Value>); 5] = [
        (
            "after the system's instructions",
            vec![
                module_message("n1", 1, "system", 0, &["Keep only confirmed facts."]),
                call("n4", 2, 2_000),
            ],
        ),
        (
            "across a gap",
            vec![
                module_prompt("n3", 3, 1_000, "Check each candidate fact."),
                call("n4", 5, 2_000),
            ],
        ),
        (
            "after a prompt with no number",
            vec![unnumbered, call("n4", 4, 2_000)],
        ),
        (
            "after a tool's result",
            vec![
                module_prompt("n2", 2, 1_000, "Check each candidate fact."),
                tool_result("n3", 3),
                call("n4", 4, 2_000),
            ],
        ),
        (
            "after a prompt with no row",
            vec![
                module_prompt("n3", 3, 1_000, "   "),
                module_message("n4", 4, "assistant", 2_000, &["Checked."]),
            ],
        ),
    ];
    for (case, messages) in cases {
        let rt = module_window(
            ModuleRun {
                anchor: "n4",
                messages,
                ..second_turn()
            },
            SideTab::Steps,
        );
        let opened = reader(&rt).unwrap();
        assert_eq!(opened.paired, None, "{case}");
        assert_eq!(opened.found, Found::At(row_of(&rt, "n4")), "{case}");
        assert!(
            line_over(&rt, SELECTED_RUN, &head_key(PANE, "n4")),
            "{case}"
        );
        assert_eq!(picked(&rt, None).as_deref(), Some("n4"), "{case}");
    }
}

/// Turn `n` of a long session: the module's prompt `p{2n-1}` and the
/// model's answer `p{2n}`.
fn turns(first: u64, last: u64) -> Vec<Value> {
    (first..=last)
        .flat_map(|n| {
            let at = 1_000 * n as i64;
            [
                module_prompt(
                    &format!("p{}", 2 * n - 1),
                    2 * n - 1,
                    at,
                    &format!("Check part {n} of the facts."),
                ),
                module_message(
                    &format!("p{}", 2 * n),
                    2 * n,
                    "assistant",
                    at + 500,
                    &[&format!("Part {n} of the facts is checked.")],
                ),
            ]
        })
        .collect()
}

/// The older page `messages` answering the read the reader asked for.
fn answer_older(rt: &mut Runtime<App>, messages: Vec<Value>, earlier: bool) {
    rt.update(move |s, _| {
        let asked = s
            .pop_retention_read()
            .expect("the reader asked for the older page");
        assert!(s.pop_retention_read().is_none(), "one page at a time");
        let reply = json!({"result": {"messages": messages}});
        let mut page = transcript::page(reply.to_string().as_bytes()).unwrap();
        let first = page.messages.first().and_then(|message| message.ordinal);
        page.before = first.filter(|_| earlier).map(Before::Ordinal);
        let key = module_chat();
        s.data
            .update_transcript(&key, |held| held.apply_older(&key, &asked, Ok(page)));
        answer_wakes(s);
    });
}

#[test]
fn a_run_in_the_middle_of_a_long_session_opens_on_its_prompt_and_stays_there() {
    // The run answers turn 20 of 40; the reader holds turns 11 to 40.
    let mut rt = module_window(
        ModuleRun {
            anchor: "p40",
            messages: turns(11, 40),
            earlier: true,
            ..long_session()
        },
        SideTab::Steps,
    );
    let prompt = row_of(&rt, "p39");
    assert!(
        in_chat(&rt, "Check part 20 of the facts."),
        "the prompt is in sight"
    );
    assert!(
        line_over(&rt, SELECTED_RUN, &prompt),
        "with its line over it"
    );
    assert!(
        line_over(&rt, SELECTED_RUN, &head_key(PANE, "p39")),
        "the picked step is in sight under its line"
    );
    assert!(
        !in_chat(&rt, "Part 40 of the facts is checked."),
        "not the session's end"
    );
    // A step picked by hand stays picked as the page before comes in, and
    // the chat does not jump. The chat may have asked for that page itself,
    // as any read-only chat with its first rows near does.
    press(&mut rt, Pressed::Down);
    assert_eq!(picked(&rt, None).as_deref(), Some("p40"));
    let top = rect_of(&rt, &prompt);
    if !rt
        .state
        .data
        .transcripts
        .of(&module_chat())
        .unwrap()
        .reading_older
    {
        rt.update(|s, _| {
            s.read_older_page(&module_chat(), false);
        });
    }
    answer_older(&mut rt, turns(1, 10), false);
    settle(&mut rt, 6);
    assert_eq!(picked(&rt, None).as_deref(), Some("p40"));
    assert_eq!(rect_of(&rt, &prompt), top, "the chat stayed where it was");
    // Opening a step and closing it leaves both where they were.
    press(&mut rt, Pressed::Enter);
    assert_eq!(step_on_top(&rt).as_deref(), Some("p40"));
    press(&mut rt, Pressed::Escape);
    assert_eq!(rect_of(&rt, &prompt), top, "the chat stayed where it was");
    assert_eq!(picked(&rt, None).as_deref(), Some("p40"));
    rt.update(|s, _| assert!(s.pop_retention_read().is_none(), "no page was drained"));
}

#[test]
fn steps_show_nothing_to_pick_until_the_run_is_found_on_an_older_page() {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| {
        s.work_side.tab = SideTab::Steps;
        open_module_run(
            s,
            &ModuleRun {
                anchor: "p20",
                messages: turns(11, 40),
                earlier: true,
                ..long_session()
            },
        );
        s.set_retention_clock(Instant::now());
    });
    settle(&mut rt, 6);
    assert_eq!(reader(&rt).unwrap().found, Found::Finding);
    let step_rows = |rt: &Runtime<App>| {
        live_elements(rt).into_iter().any(|element| {
            element
                .key
                .is_some_and(|key| key.starts_with(&format!("step-log-head-{PANE}-")))
        })
    };
    assert!(
        !step_rows(&rt),
        "no step is drawn while the run is looked for"
    );
    assert!(shows(&rt, offer::FINDING));
    press(&mut rt, Pressed::Down);
    press(&mut rt, Pressed::Enter);
    assert_eq!(
        step_on_top(&rt),
        None,
        "no step opens while the run is looked for"
    );
    answer_older(&mut rt, turns(1, 10), false);
    until_found(&mut rt);
    assert!(step_rows(&rt));
    assert_eq!(picked(&rt, None).as_deref(), Some("p19"));
    assert!(line_over(&rt, SELECTED_RUN, &row_of(&rt, "p19")));
    rt.update(|s, _| assert!(s.pop_retention_read().is_none(), "one older page only"));
}

#[test]
fn back_and_forward_keep_the_view_only_for_the_same_message() {
    let mut rt = module_window(
        ModuleRun {
            anchor: "p40",
            messages: turns(11, 40),
            earlier: true,
            ..long_session()
        },
        SideTab::Details,
    );
    // The person picks the next step, and goes to the chat's end.
    press_letter(&mut rt, "t");
    press(&mut rt, Pressed::Down);
    press_letter(&mut rt, "t");
    press(&mut rt, Pressed::End);
    let end = "Part 40 of the facts is checked.";
    wait_for(&mut rt, "End to reach the session's end", |rt| {
        in_chat(rt, end)
    });
    settle(&mut rt, 4);
    let kept = reader(&rt).unwrap().view.borrow().clone();
    assert_eq!(kept.pick.as_deref(), Some("p40"));
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none());
    // Unchanged: Forward gives the place, the pick and the keyboard back,
    // rather than going to the run's line again.
    crate::screen_tests::go_in_history(&mut rt, true);
    until_found(&mut rt);
    assert_eq!(picked(&rt, None).as_deref(), Some("p40"));
    wait_for(&mut rt, "the chat back where it was", |rt| in_chat(rt, end));
    assert!(!in_chat(&rt, "Check part 20 of the facts."));
    assert_eq!(focused(&rt), kept.focus);
    // An earlier message of the run is confirmed while the reader is shut:
    // Forward opens there, and the kept view goes.
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    rt.update(|s, _| feed_module_step(s, "p38", 1));
    crate::screen_tests::go_in_history(&mut rt, true);
    until_found(&mut rt);
    let opened = reader(&rt).unwrap();
    assert_eq!(opened.target.message, "p38");
    assert_eq!(picked(&rt, None).as_deref(), Some("p37"));
    wait_for(&mut rt, "the new run's prompt", |rt| {
        in_chat(rt, "Check part 19 of the facts.")
    });
    assert!(
        !in_chat(&rt, end),
        "the kept place went with the old message"
    );
}

/// The second window, keyed `B`, on the first one's page.
const B: &str = "run-reader-b";

fn draw_in(rt: &mut Runtime<App>, window: Option<&'static str>) {
    rt.set_window_key(window);
    settle(rt, 4);
}

#[test]
fn two_windows_share_the_side_and_keep_their_own_run_pick_and_place() {
    let mut rt = module_window(second_turn(), SideTab::Details);
    // A later step names an earlier message of the run: the first window
    // stays where it landed, the second opens there.
    rt.update(|s, _| {
        feed_module_step(s, "summary-m3", 1);
        s.open_test_window(B);
    });
    rt.set_window_key(Some(B));
    rt.update(|s, tx| {
        let page = s.windows.get(None::<&str>).pages.shown.clone();
        s.open_view(&page, tx);
        let window = s.windows.id_of(Some(B));
        open_module_run_in(s, window, &second_turn());
    });
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if reader_in(&rt, Some(B)).is_some_and(|opened| matches!(opened.found, Found::At(_))) {
            break;
        }
    }
    settle(&mut rt, 4);
    let (a, b) = (
        reader_in(&rt, None).unwrap(),
        reader_in(&rt, Some(B)).unwrap(),
    );
    assert_eq!(a.target.message, "summary-m5");
    assert_eq!(b.target.message, "summary-m3");
    assert_ne!(
        a.subject.key(),
        b.subject.key(),
        "each window keeps its own chat"
    );
    assert_eq!(picked(&rt, None).as_deref(), Some("summary-m4"));
    assert_eq!(picked(&rt, Some(B)).as_deref(), Some("summary-m2"));
    // The tab and the side's open state are Delegated work's, shared by
    // every window: a change in one reaches the other.
    press_letter(&mut rt, "t");
    assert_eq!(rt.state.work_side.tab, SideTab::Steps);
    draw_in(&mut rt, None);
    let texts: Vec<String> = live_elements(&rt)
        .into_iter()
        .filter_map(|element| element.text)
        .collect();
    assert!(
        texts.iter().any(|text| text == "WHOLE SESSION"),
        "the first window shows the steps too: {texts:?}"
    );
    press(&mut rt, Pressed::Up);
    assert_eq!(picked(&rt, None).as_deref(), Some("summary-m3"));
    assert_eq!(
        picked(&rt, Some(B)).as_deref(),
        Some("summary-m2"),
        "B's pick is its own"
    );
    press_letter(&mut rt, "i");
    assert!(!rt.state.work_side.open());
    draw_in(&mut rt, Some(B));
    assert!(!shows(&rt, "Whole session") && !shows(&rt, "WHOLE SESSION"));
    // Closing one window's reader leaves the other's as it was.
    press(&mut rt, Pressed::Escape);
    assert!(reader_in(&rt, Some(B)).is_none());
    let a = reader_in(&rt, None).unwrap();
    assert_eq!(a.target.message, "summary-m5");
    assert_eq!(picked(&rt, None).as_deref(), Some("summary-m3"));
}

#[test]
fn the_reader_reads_nothing_more_as_it_shows_switches_tabs_resizes_and_rests() {
    let mut rt = window_of(SIZE);
    rt.update(|s, _| {
        s.data.work_calls = Some(Vec::new());
        s.data.step_pages = Some(Vec::new());
        open_module_run(s, &second_turn());
        s.set_retention_clock(Instant::now());
    });
    until_found(&mut rt);
    let reads = |rt: &mut Runtime<App>| {
        let mut taken = 0;
        rt.update(|s, _| {
            taken = runs_tab::take_detail_reads(s).len()
                + s.data.work_calls.as_ref().map_or(0, Vec::len)
                + s.data.step_pages.as_ref().map_or(0, Vec::len)
                + usize::from(s.pop_retention_read().is_some());
        });
        taken
    };
    assert_eq!(reads(&mut rt), 0, "showing the run read nothing more");
    press_letter(&mut rt, "t");
    press_letter(&mut rt, "t");
    assert_eq!(reads(&mut rt), 0, "switching tabs read nothing");
    rt.set_viewport((980., 640.), 1.);
    settle(&mut rt, 6);
    rt.set_viewport((1728., 1080.), 1.);
    settle(&mut rt, 6);
    assert_eq!(reads(&mut rt), 0, "resizing read nothing");
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
    assert_eq!(reads(&mut rt), 0, "resting read nothing");
    assert!(
        !crate::screen_tests::next_frame_due(&rt),
        "a reader at rest asks for no frame"
    );
}

/// Where the surface of the dialog `at` places from the bottom of the
/// window's stack is drawn.
fn surface(rt: &Runtime<App>, at: usize) -> Option<[f32; 4]> {
    let level = format!("dialog-level-{at}");
    live_elements(rt)
        .into_iter()
        .find(|element| {
            element.key.as_deref() == Some(crate::dialog::SURFACE)
                && element.path.split('/').any(|part| part == level)
        })
        .map(|element| element.rect)
}

/// The reader stands where the run's detail under it stands, at the size
/// Delegated work's reader takes in the same window, not one step in.
#[test]
fn the_reader_takes_its_full_size_over_the_detail_at_each_design_size() {
    for ((wide, high), (width, height)) in [
        ((980., 640.), (884., 499.2)),
        ((1280., 800.), (980., 624.)),
        ((1728., 1080.), (980., 842.4)),
    ] {
        let mut rt = window_of((wide, high));
        rt.update(|s, _| open_module_run(s, &second_turn()));
        until_found(&mut rt);
        let [x, _, w, h] = surface(&rt, 1).expect("the reader over the detail");
        let size = format!("{wide}x{high}");
        assert!((w - width).abs() < 1., "{size}: {w} wide, not {width}");
        assert!((h - height).abs() < 1., "{size}: {h} tall, not {height}");
        assert!((x - (wide - width) / 2.).abs() < 1., "{size}: at {x}");
        assert!(
            surface(&rt, 0).is_some(),
            "{size}: the detail stays beneath"
        );
    }
}

/// Whether the element keyed `key` is drawn whole, none of it scrolled or
/// cut out of sight.
fn whole_in_sight(rt: &Runtime<App>, key: &str) -> bool {
    live_elements(rt).iter().any(|element| {
        element.key.as_deref() == Some(key)
            && element.visible[2] >= element.rect[2] - 0.5
            && element.visible[3] >= element.rect[3] - 0.5
            && element.visible[3] > 0.
    })
}

#[test]
fn the_five_entries_fit_whole_at_the_smallest_design_size_on_either_tab() {
    for tab in [SideTab::Details, SideTab::Steps] {
        let mut rt = window_of((980., 640.));
        rt.update(move |s, _| {
            s.work_side.tab = tab;
            open_module_run(s, &second_turn());
        });
        until_found(&mut rt);
        assert!(
            rect_of(&rt, "work-side").is_some(),
            "{tab:?}: the side is open"
        );
        for message in [
            "summary-m1",
            "summary-m2",
            "summary-m3",
            "summary-m4",
            "summary-m5",
        ] {
            let row = row_of(&rt, message);
            assert!(
                whole_in_sight(&rt, &row),
                "{tab:?}: {message} is whole in sight"
            );
        }
    }
}

#[test]
fn a_session_over_two_days_names_each_day_among_its_steps() {
    const DAY: i64 = 24 * 60 * 60 * 1000;
    let mut messages = module_session();
    for message in &mut messages[3..] {
        let at = message["createdAtMs"].as_i64().unwrap();
        message["createdAtMs"] = json!(at + DAY);
    }
    let rt = module_window(
        ModuleRun {
            messages,
            ..second_turn()
        },
        SideTab::Steps,
    );
    let (now, zone) = (rt.state.fleet_model().now, rt.state.zone());
    for at in [MODULE_AT, MODULE_AT + DAY] {
        let day = alfonso_core::panes::room::day(at, now, zone);
        assert!(shows(&rt, &day), "a line names {day}");
    }
}
