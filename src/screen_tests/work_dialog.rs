use std::cell::Cell;
use std::rc::Rc;
use std::time::Instant;

use alfonso_chat::list::sample::Sample;
use alfonso_core::{
    context_parts::Row,
    history::Shown,
    model::Work,
    panes::work_side::SideTab,
    wire::session_facts::{RUNNING_EVERY, SessionFacts, SessionUsage},
};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::json;

use super::{
    chat_marks::frame_until, click, paired_reads, press_return, rect_of, settle, top_of, window_of,
};
use crate::{
    dialog::{
        self,
        work::{
            self, PANE,
            scene::{self, FIRST},
        },
    },
    holder::pane_key,
    source::work_reads::Read,
    state::App,
    views::Component,
};

fn window(size: (f32, f32), long: bool) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(|s, tx| {
        scene::seed(s, long);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 4);
    rt
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn letter(rt: &mut Runtime<App>, letter: &str) {
    key(rt, Key::Text(letter.into()));
}

fn hit(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} should be in sight"));
    click(rt, rect);
    settle(rt, 3);
}

fn hit_row(rt: &mut Runtime<App>, at: usize) {
    let key = crate::panes::work::row_key_at(&rt.state, 2, at);
    hit(rt, &key);
}

fn drawn_words(rt: &Runtime<App>, expected: &str) {
    let phrases: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|item| !item.exiting && item.path.contains("/context-part/"))
        .flat_map(|item| [item.text, item.label].into_iter().flatten())
        .map(|words| words.replace(['\u{2066}', '\u{2069}'], ""))
        .collect();
    assert!(
        phrases.iter().any(|words| words.contains(expected)),
        "missing {expected:?}: {phrases:?}"
    );
}

fn focus(rt: &mut Runtime<App>) -> Option<String> {
    let mut found = None;
    rt.update(|_, tx| found = tx.focused().map(str::to_owned));
    found
}

fn reach(rt: &mut Runtime<App>, at: usize) {
    key(rt, Key::Home);
    for _ in 0..at {
        key(rt, Key::Down);
    }
    press_return(rt, false);
    settle(rt, 3);
}

fn first() -> alfonso_core::wire::transcript::Key {
    ("broca".into(), FIRST.into())
}

#[test]
fn failed_worker_row_opens_its_failure_and_time() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, tx| {
        scene::worker_endings(s);
        tx.focus(pane_key(2), false);
    });
    frame_until(
        &mut rt,
        |rt| rect_of(rt, &crate::panes::work::row_key_at(&rt.state, 2, 0)).is_some(),
        "the failed worker row mounts",
    );
    let elements = rt.elements();
    assert!(
        elements
            .iter()
            .any(|e| !e.exiting && e.role == "img" && e.label.as_deref() == Some("Failed"))
    );
    assert!(
        elements
            .iter()
            .any(|e| !e.exiting && e.role == "img" && e.label.as_deref() == Some("Stopped"))
    );
    hit_row(&mut rt, 0);
    frame_until(
        &mut rt,
        |rt| rect_of(rt, "work-side-ending-reason").is_some(),
        "the failed worker’s details show why",
    );
    let elements = rt.elements();
    let element = |key| {
        elements
            .iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap()
    };
    let failed = element("work-side-Failed");
    assert!(failed.label.as_deref().unwrap().starts_with("Failed: "));
    assert_eq!(
        element("work-side-Took").label.as_deref(),
        Some("Took: 17s")
    );
    let reason = element("work-side-ending-reason");
    assert_eq!(
        reason.text.as_deref(),
        Some("The model refused the request.")
    );
    assert_eq!(reason.help.as_deref(), Some(scene::FAILURE));
    assert_eq!(reason.text_color, Some(rt.state.palette.danger));
    assert!(reason.visible[3] >= reason.rect[3]);
    assert_eq!(
        element("work-side-copy-reason").label.as_deref(),
        Some("Copy reason")
    );
}

#[test]
fn worker_failure_arriving_while_open_puts_the_time_first() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| scene::show(s, "details"));
    frame_until(
        &mut rt,
        |rt| top_of(rt, "MODEL").is_some(),
        "the live worker starts with its model",
    );
    let model = top_of(&rt, "MODEL").unwrap();
    rt.update(|s, _| {
        let item = s
            .model
            .work
            .values_mut()
            .flatten()
            .find(|row| row.id == "mason-1")
            .unwrap();
        item.state = "error".into();
        item.ended_at = item.started_at.map(|at| at + 17_000);
        item.failure = Some(scene::FAILURE.into());
    });
    frame_until(
        &mut rt,
        |rt| rect_of(rt, "work-side-ending-reason").is_some(),
        "the open window learns of the failure",
    );
    assert_eq!(
        top_of(&rt, "TIME"),
        Some(model),
        "the top of Details stays in sight as Time moves first"
    );
    assert!(top_of(&rt, "The model refused the request.").is_some());
}

#[test]
fn chat_addresses_worker_arrivals_to_mason_without_a_creature() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| scene::addressee(s));
    settle(&mut rt, 4);
    for row in ["message-carried:arrival", "message-woken:arrival:0"] {
        addressed_to(&rt, row, "Mason", Some(28.));
    }

    let mut narrow = window_of((900., 700.));
    narrow.update(|s, _| {
        scene::addressee(s);
        s.work_side.layout = s.work_side.layout.with_work(750.);
        s.work_side.set_open(true);
    });
    settle(&mut narrow, 4);
    addressed_to(&narrow, "message-carried:arrival", "Mason", Some(16.));

    // Show the very same received words as Alma's own chat instead.
    rt.update(|s, _| {
        let (_, key) = work::opened(s, crate::state::FIRST)
            .unwrap()
            .reader()
            .unwrap();
        let agent = s
            .model
            .agents
            .iter()
            .find(|a| a.name == "Alma")
            .unwrap()
            .id
            .clone();
        s.close_dialog(crate::state::FIRST);
        s.show_alone(agent.clone());
        s.data.residences.rows.insert(
            agent.clone(),
            serde_json::from_value(json!({
                "agentId": agent, "activity": "idle",
                "residence": {"harness": key.0, "session": key.1, "state": "active"},
            }))
            .unwrap(),
        );
        s.chat_pick(
            crate::state::FIRST,
            &agent,
            crate::chat::levels::Level::Everything,
        );
    });
    settle(&mut rt, 4);
    for row in ["message-carried:arrival", "message-woken:arrival:0"] {
        addressed_to(&rt, row, "Alma", None);
    }
}

/// A worker's question goes to the Alfonso that launched it, not to the
/// person: the rows of the asks a Mason filed name Clio, whose Delegated
/// work the transcript was opened from.
#[test]
fn a_workers_ask_rows_name_the_fonso_that_launched_it() {
    let mut rt = window_of((1280., 800.));
    rt.update(|s, _| scene::worker_ask(s));
    frame_until(
        &mut rt,
        |rt| top_of(rt, "Asked Clio").is_some(),
        "the worker's ask should read Asked Clio",
    );
    assert!(top_of(&rt, "Asked you").is_none());
    assert!(top_of(&rt, "Asked its Fonso").is_none());
}

fn addressed_to(rt: &Runtime<App>, row: &str, recipient: &str, sign_size: Option<f32>) {
    let elements = rt.elements();
    let card = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(row))
        .unwrap_or_else(|| {
            let rows = elements.iter().filter(|e| e.path.contains("/rows-"));
            let rows: Vec<_> = rows.filter_map(|e| e.key.as_deref()).collect();
            panic!("{row} isn't among {rows:?}")
        });
    let path = format!("{}/", card.path);
    let shown = |e: &&rune::ElementInfo| {
        e.path.starts_with(&path) && !e.exiting && e.visible[2] > 0. && e.visible[3] > 0.
    };
    let names: Vec<_> = elements
        .iter()
        .filter(shown)
        .filter_map(|e| e.text.as_deref())
        .filter(|name| matches!(*name, "Alma" | "Mason"))
        .collect();
    assert_eq!(
        names,
        ["Alma", recipient],
        "{row} must read Alma → {recipient}"
    );

    // The arrow is an icon too, but only the recipient's sign sits in a disc.
    let discs: Vec<_> = elements
        .iter()
        .filter(shown)
        .filter(|e| e.role == "icon")
        .filter_map(|e| e.parent.map(|parent| &elements[parent]))
        .filter(|e| e.radius > 0. && e.fill == rt.state.palette.chat_hover)
        .collect();
    match sign_size {
        Some(size) => assert!(
            matches!(&discs[..], [disc] if disc.rect[2..] == [size, size]),
            "{row} must draw a sign in a {size}-point disc instead of a creature"
        ),
        None => assert!(discs.is_empty(), "{row} must not draw a work sign"),
    }
}

#[test]
fn return_reads_the_masons_transcript_with_the_saved_side_and_escape_restores_the_pane() {
    let mut rt = window((1728., 1080.), false);
    rt.update(|s, _| s.work_side.set_open(false));
    reach(&mut rt, 0);
    assert!(top_of(&rt, "Reading the plan first.").is_some());
    assert!(rect_of(&rt, "work-side").is_none());
    assert_eq!(focus(&mut rt), Some(pane_key(PANE)));
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, dialog::SURFACE).is_none());
    assert_eq!(focus(&mut rt), Some(pane_key(2)));
}

#[test]
fn the_side_keeps_its_width_when_t_switches_between_details_and_steps() {
    let mut rt = window((1728., 1080.), false);
    reach(&mut rt, 0);
    assert_eq!(rt.state.work_side.tab, SideTab::Details);
    let details = rect_of(&rt, "work-side").expect("the side is open");
    letter(&mut rt, "t");
    assert_eq!(rt.state.work_side.tab, SideTab::Steps);
    let steps = rect_of(&rt, "work-side").expect("the side stays open");
    assert_eq!(
        details[2], steps[2],
        "Details and Steps draw the side at one width"
    );
}

#[test]
fn i_and_t_keep_the_side_and_tab_as_left_in_the_next_dialog() {
    let mut rt = window((1728., 1080.), false);
    reach(&mut rt, 0);
    assert!(top_of(&rt, "CONTEXT BREAKDOWN").is_some());
    letter(&mut rt, "i");
    assert!(rect_of(&rt, "work-side").is_none());
    letter(&mut rt, "i");
    assert!(rect_of(&rt, "work-side").is_some());
    letter(&mut rt, "t");
    assert_eq!(rt.state.work_side.tab, SideTab::Steps);
    assert!(rect_of(&rt, "work-side-details-body").is_none());
    assert!(rt.elements().iter().any(|el| {
        el.key
            .as_ref()
            .is_some_and(|k| k.starts_with("step-log-row-"))
    }));
    key(&mut rt, Key::Escape);
    hit_row(&mut rt, 1);
    assert_eq!(rt.state.work_side.tab, SideTab::Steps);
    assert!(rect_of(&rt, "work-side-details-body").is_none());
    hit(&mut rt, "work-details");
    assert!(rect_of(&rt, "work-side").is_none());
    hit(&mut rt, dialog::CLOSE_BUTTON);
    assert_eq!(focus(&mut rt), Some(pane_key(2)));
    reach(&mut rt, 0);
    assert!(rect_of(&rt, "work-side").is_none());
}

#[test]
fn a_refused_sidekick_keeps_the_work_record_but_not_stale_session_counts() {
    use alfonso_core::wire::{Op, transcript::NotReadable};
    let mut rt = window_of((1280., 820.));
    rt.update(|s, _| {
        let agent = scene::seed(s, false);
        // The row in the list, which the open dialog goes by.
        let item = &mut s.model.work.get_mut(&agent).unwrap()[1];
        assert_eq!(item.kind, "Sidekick");
        item.model = Some("sample/recorded-model".into());
        item.variant = Some("high".into());
        let item = item.clone();
        assert!(work::open(s, crate::state::FIRST, &agent, &item));
        s.data.work_facts.apply(
            &first(),
            Ok(SessionFacts {
                model: None,
                usage: Some(SessionUsage {
                    input: Some(7234),
                    ..Default::default()
                }),
            }),
        );
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "7,234").is_some());
    rt.update(|s, _| {
        let refusal = NotReadable::from_code(
            Op::OccipitalTranscriptPage.name(),
            NotReadable::CODE,
            "denied",
        )
        .unwrap();
        s.data.refuse_chat_read(&first(), refusal);
    });
    settle(&mut rt, 3);
    for label in [
        NotReadable::words(sentences::Language::English).as_str(),
        "Token counts are unavailable for this chat.",
        "Recorded Model",
        "High",
        "42s",
    ] {
        assert!(top_of(&rt, label).is_some(), "missing {label}");
    }
    assert!(top_of(&rt, "7,234").is_none());
    assert!(top_of(&rt, "Reading…").is_none());
}

/// Nothing comes in while the worker's model is silent, and the time goes on.
#[test]
fn the_time_that_a_worker_runs_goes_on_beside_its_transcript() {
    let mut rt = window((1728., 1080.), false);
    let now = rt.state.model.now;
    let clock = Rc::new(Cell::new(now));
    let counts = clock.clone();
    rt.update(|s, _| s.test_clock = Some(counts));
    reach(&mut rt, 0);
    settle(&mut rt, 60);
    assert!(top_of(&rt, "4m 7s").is_some());
    let built = rt.stats.commits;
    for (after, words) in [(1, "4m 8s"), (53, "5m 0s")] {
        clock.set(now + after * 1_000);
        settle(&mut rt, 3);
        assert!(top_of(&rt, words).is_some(), "{words}");
    }
    assert_eq!(rt.stats.commits, built, "views built for a second");
}

#[test]
fn details_shows_running_finished_unread_and_refused_session_facts() {
    let mut rt = window((1728., 1080.), false);
    reach(&mut rt, 0);
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(top_of(&rt, "Still running").is_some());
    assert!(top_of(&rt, "Running for").is_some());
    rt.update(|s, _| {
        s.data
            .work_facts
            .apply(&first(), Err("The session did not answer.".into()))
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "The session did not answer.").is_some());
    key(&mut rt, Key::Escape);
    rt.update(|s, _| {
        s.data.work_facts.apply(
            &first(),
            Ok(SessionFacts {
                model: None,
                usage: Some(SessionUsage {
                    input: Some(1234),
                    ..Default::default()
                }),
            }),
        )
    });
    reach(&mut rt, 1);
    assert!(top_of(&rt, "Still running").is_none());
    assert!(top_of(&rt, "Took").is_some());
    assert!(top_of(&rt, "42s").is_some());
    assert!(top_of(&rt, "1,234").is_some());
}

#[test]
fn a_picked_context_part_reads_once_per_open_and_return_while_waiting_does_not_read_again() {
    let mut rt = window((1000., 700.), false);
    rt.update(|s, _| {
        use alfonso_core::wire::context::{Breakdown, Part, SessionRef};
        s.data.context_part_calls = Some(Vec::new());
        let (runner, session) = first();
        let session = SessionRef {
            harness: runner.clone(),
            runner,
            session,
        };
        let parts = [("system_prompt", 120), ("tool_definitions", 20)]
            .into_iter()
            .map(|(part, tokens)| Part {
                part: part.into(),
                tokens: Some(tokens),
                estimate: false,
                count: None,
            })
            .collect();
        s.data.work_breakdowns.set_asked(&session);
        s.data.work_breakdowns.apply(
            &session,
            Ok(Breakdown {
                managed: true,
                parts,
                unattributed: None,
                total: None,
                window: None,
                items: None,
            }),
        );
    });
    reach(&mut rt, 0);
    let picked = |rt: &Runtime<App>, key| {
        rt.elements()
            .into_iter()
            .any(|el| !el.exiting && el.key.as_deref() == Some(key) && el.fill.a > 0.05)
    };
    letter(&mut rt, "b");
    assert!(picked(&rt, "breakdown-side-system_prompt"));
    assert!(!picked(&rt, "breakdown-side-tool_definitions"));
    rt.key(KeyEvent {
        key: Key::Text("B".into()),
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 2);
    assert!(picked(&rt, "breakdown-side-tool_definitions"));
    assert!(!picked(&rt, "breakdown-side-system_prompt"));
    let calls = |rt: &Runtime<App>| rt.state.data.context_part_calls.as_ref().unwrap().len();
    assert_eq!(calls(&rt), 0, "picking a part should not read it");
    press_return(&mut rt, false);
    settle(&mut rt, 4);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(dialog::Dialog::ContextPart(_))
    ));
    assert!(top_of(&rt, "Reading…").is_some());
    assert_eq!(
        calls(&rt),
        1,
        "opening one part must start exactly one read"
    );
    let call = &rt.state.data.context_part_calls.as_ref().unwrap()[0];
    assert_eq!(call.request.row, Row::ToolDefinitions);
    assert_eq!(call.request.session.runner, "broca");
    assert_eq!(call.request.session.harness, "broca");
    assert_eq!(call.request.session.session, FIRST);
    press_return(&mut rt, false);
    settle(&mut rt, 4);
    assert_eq!(
        calls(&rt),
        1,
        "Return while the reader is open must not start another read"
    );
    rt.state.data.context_part_calls.as_ref().unwrap()[0]
        .answer
        .send(Ok(scene::recorded_part(Row::ToolDefinitions)))
        .unwrap();
    settle(&mut rt, 4);
    assert!(top_of(&rt, "Tool definitions").is_some());
    drawn_words(&rt, "Run a shell command (fixture).");
    assert!(rect_of(&rt, "context-part-params").is_some());
    key(&mut rt, Key::Down);
    drawn_words(&rt, "Read a file (fixture).");
    hit(&mut rt, "context-tool-schema");
    assert_eq!(calls(&rt), 1, "reading the answer must not read it again");
    key(&mut rt, Key::Escape);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(dialog::Dialog::Work(_))
    ));
    assert!(picked(&rt, "breakdown-side-tool_definitions"));
    assert_eq!(focus(&mut rt), Some(pane_key(PANE)));
    press_return(&mut rt, false);
    settle(&mut rt, 4);
    assert_eq!(calls(&rt), 2, "reopening asks for the latest part");
}

#[test]
fn tool_definitions_draws_a_tag_named_in_the_description() {
    use alfonso_core::context_parts::{Body, EntryBody};

    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| {
        scene::show(s, "details");
        s.data.context_part_calls = Some(Vec::new());
    });
    settle(&mut rt, 4);
    hit(&mut rt, "breakdown-side-tool_definitions");
    let calls = rt.state.data.context_part_calls.as_ref().unwrap();
    let [call] = calls.as_slice() else {
        panic!("opening Tool definitions should read the part once");
    };
    assert_eq!(call.request.row, Row::ToolDefinitions);

    let description = "Memories already in <project-memory> and the live tail are filtered out.";
    let mut part = scene::recorded_part(Row::ToolDefinitions);
    let Body::Entries(entries) = &mut part.body else {
        panic!("Tool definitions should have entries");
    };
    let EntryBody::Tool(tool) = &mut entries[0].body else {
        panic!("the first Tool definitions entry should be a tool");
    };
    tool.description = description.into();
    call.answer.send(Ok(part)).unwrap();

    frame_until(
        &mut rt,
        |rt| rect_of(rt, "context-tool-schema").is_some(),
        "the tool definition did not open",
    );
    drawn_words(&rt, description);
}

#[test]
fn pressing_a_context_row_reads_it_and_try_again_only_reads_after_a_failure() {
    let mut rt = window_of((1728., 1080.));
    rt.update(|s, _| {
        scene::show(s, "details");
        s.data.context_part_calls = Some(Vec::new());
    });
    settle(&mut rt, 4);
    hit(&mut rt, "breakdown-side-system_prompt");
    let calls = rt.state.data.context_part_calls.as_ref().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].request.row, Row::SystemPrompt);
    calls[0]
        .answer
        .send(Err("The runner did not answer.".into()))
        .unwrap();
    settle(&mut rt, 4);
    assert!(top_of(&rt, "The runner did not answer.").is_some());
    hit(&mut rt, "context-part-retry");
    let calls = rt.state.data.context_part_calls.as_ref().unwrap();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].request, calls[1].request);
    calls[1]
        .answer
        .send(Ok(scene::recorded_part(Row::SystemPrompt)))
        .unwrap();
    settle(&mut rt, 4);
    drawn_words(&rt, "You are a synthetic agent (second).");
    assert!(rect_of(&rt, "context-part-retry").is_none());
}

#[test]
fn a_closed_side_reads_nothing_and_an_open_side_reads_once_then_only_while_running() {
    let mut rt = window((1728., 1080.), false);
    rt.update(|s, _| {
        s.work_side.set_open(false);
        s.data.work_calls = Some(Vec::new());
    });
    reach(&mut rt, 0);
    assert!(
        rt.state.data.work_calls.as_ref().unwrap().is_empty(),
        "a closed side sent a read"
    );
    letter(&mut rt, "i");
    let reads = rt.state.data.work_calls.as_ref().unwrap();
    assert!(matches!(reads.as_slice(), [Read::Facts(key), Read::Breakdown(_)] if key == &first()));
    settle(&mut rt, 3);
    assert_eq!(rt.state.data.work_calls.as_ref().unwrap().len(), 2);

    // Leave a successful read whose chat has advanced since the last request.
    let old_read = |s: &mut App| {
        let revision = s.data.chat_list_revision(&first());
        s.data.work_facts.begin(
            &first(),
            revision.wrapping_add(1),
            Instant::now() - RUNNING_EVERY,
        );
        s.data
            .work_facts
            .apply(&first(), Ok(SessionFacts::default()));
    };
    rt.update(|s, _| old_read(s));
    settle(&mut rt, 3);
    let reads = rt.state.data.work_calls.as_ref().unwrap();
    assert!(matches!(&reads[2..], [Read::Facts(key), Read::Breakdown(_)] if key == &first()));
    key(&mut rt, Key::Escape);
    rt.update(|s, _| old_read(s));
    reach(&mut rt, 1);
    assert_eq!(
        rt.state.data.work_calls.as_ref().unwrap().len(),
        4,
        "a finished task read again"
    );
}

#[test]
fn sidekick_tasks_stand_above_the_transcript_and_pick_their_own_sessions() {
    let mut rt = window((1728., 1080.), false);
    hit_row(&mut rt, 1);
    assert!(top_of(&rt, "Reading the plan first.").is_some());
    let [_, row_y, _, row_h] = rect_of(&rt, "work-tasks").expect("task choices");
    let [_, head_y, _, head_h] = rect_of(&rt, dialog::HEAD).unwrap();
    assert!(head_y + head_h <= row_y);
    assert!(
        row_y + row_h <= rect_of(&rt, &crate::holder::pane_key(dialog::work::PANE)).unwrap()[1]
    );
    hit(&mut rt, "work-task-1");
    assert!(top_of(&rt, "synthetic please").is_some());
    assert!(top_of(&rt, "Reading the plan first.").is_none());
}

#[test]
fn released_sidekick_task_shows_a_notice_without_reading_its_session() {
    const RELEASED: &str = "alfonso:sidekick-map-first";
    const KEPT: &str = "alfonso:sidekick-map-retry";
    const NOTICE: &str = "This chat is no longer kept.";
    let mut window = paired_reads::window_with_recorder(|s, agent, here| {
        s.show_pane_alone(agent.to_owned(), Component::Work);
        s.work_side.set_open(true);
        assert!(work::open(
            s,
            crate::state::FIRST,
            agent,
            &scene::retries_item()
        ));
        here.reply_when(
            "session.transcript_page",
            json!({"session": KEPT}),
            include_bytes!(
                "../../fixtures/phone-reader-broca-renumber-v1/02-after-newest-page.json"
            )
            .as_slice(),
        );
    });
    window.until("the released task's notice", |rt| {
        top_of(rt, NOTICE).is_some()
    });
    assert!(window.rt.elements().iter().any(|item| {
        !item.exiting
            && item.path.ends_with("/work-task-0")
            && item.label.as_deref().is_some_and(|label| {
                label.starts_with("1. Map the execution history") && label.ends_with(" · not kept")
            })
    }));
    assert!(top_of(&window.rt, "· not kept").is_some());
    assert!(top_of(&window.rt, "· attempt 2").is_some());

    hit(&mut window.rt, "work-task-1");
    window.until("the kept task's recorded chat", |rt| {
        paired_reads::drawn(rt, paired_reads::REMOTE_WORDS)
    });
    assert!(
        window
            .here
            .asked()
            .iter()
            .any(|asked| { asked.method == "session.chat_watch" && asked.names(KEPT) })
    );
    hit(&mut window.rt, "work-task-0");
    window.until("the released task's notice again", |rt| {
        top_of(rt, NOTICE).is_some()
    });
    assert!(
        window
            .here
            .asked()
            .iter()
            .all(|asked| !asked.names(RELEASED)),
        "opening the released task requested its session"
    );
}

#[test]
fn return_on_a_consult_or_campaign_opens_its_chart_and_never_a_transcript() {
    let mut rt = window((1728., 1080.), false);
    for at in [2, 3] {
        reach(&mut rt, at);
        assert!(
            !matches!(
                *rt.state.windows.first().dialog,
                Some(dialog::Dialog::Work(_))
            ),
            "a chart row opened a transcript"
        );
        assert!(
            matches!(
                *rt.state.windows.first().dialog,
                Some(dialog::Dialog::RunChart(_))
            ),
            "a row with a chart did not open it"
        );
        key(&mut rt, Key::Escape);
        assert!(rt.state.windows.first().dialog.is_none());
    }
}

#[test]
fn back_reopens_the_closed_work_reading_then_closes_it_on_the_previous_stop() {
    let mut rt = window((1728., 1080.), false);
    reach(&mut rt, 0);
    key(&mut rt, Key::Escape);
    assert!(rect_of(&rt, dialog::SURFACE).is_none());
    hit(&mut rt, "go-back");
    assert!(
        matches!(rt.state.windows.first().dialog.as_ref().and_then(dialog::Dialog::reading), Some(Shown::Work(work)) if work.item == "mason-1")
    );
    assert!(top_of(&rt, "Reading the plan first.").is_some());
    hit(&mut rt, "reading-go-back");
    assert!(rect_of(&rt, dialog::SURFACE).is_none());
}

#[test]
fn at_1000_by_700_long_names_give_way_to_the_side_and_close_button() {
    let mut rt = window((1000., 700.), true);
    reach(&mut rt, 0);
    let [x, y, w, h] = rect_of(&rt, dialog::SURFACE).unwrap();
    assert!(x > 0. && x + w < 1000. && y > 0. && y + h < 700.);
    assert_eq!(w, 904.);
    let title = rect_of(&rt, "work-dialog-title").unwrap();
    let details = rect_of(&rt, "work-details").unwrap();
    let close = rect_of(&rt, dialog::CLOSE_BUTTON).unwrap();
    let side = rect_of(&rt, "work-side").unwrap();
    let details_body = rect_of(&rt, "work-side-details-body").unwrap();
    assert!(title[0] + title[2] <= details[0]);
    assert!(details[0] + details[2] <= close[0]);
    assert!(close[1] + close[3] <= side[1]);
    assert!(side[0] + side[2] <= x + w);
    // The side is as wide as a step row needs, Details too, and leaves the
    // transcript more than its least.
    assert_eq!(side[2], 440.);
    assert!(details_body[3] > 400.);
    assert!(details_body[1] + details_body[3] <= y + h);
    // The first group stands as far under the tabs as under another group.
    let room = top_of(&rt, "MODEL").unwrap() - details_body[1];
    assert!((15. ..=17.).contains(&room), "{room}");
    // A screen reader is told which of the side's tabs is showing.
    let showing = ["work-side-details", "work-side-steps"].map(|key| {
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(key) && e.item_selected)
    });
    assert_eq!(showing, [true, false]);
}

#[test]
fn steps_in_sight_have_older_ones_read_through_poll_in_the_pane_and_the_dialog() {
    for is_dialog in [false, true] {
        let mut rt = window((1000., 700.), false);
        rt.update(|s, _| {
            let key = first();
            let page = json!({"nextBeforeOrdinal": 10, "messages": [{"messageId": "m10", "ordinal": 10,
                "role": "user", "parts": [{"type": "text", "text": "One visible step."}]}]});
            s.data.hold_chat_list(&key, &Sample::of_page(&page));
            let agent = s.windows.first().focus.clone();
            if is_dialog {
                s.work_side.tab = SideTab::Steps;
                let item: Work = s.model.work[&agent][0].clone();
                assert!(work::open(s, crate::state::FIRST,  &agent, &item));
            } else {
                s.data.residences.rows.insert(agent.clone(), serde_json::from_value(json!({ "agentId":agent,"activity":"idle","residence":{"harness":key.0,"session":key.1,"state":"active"} })).unwrap());
                s.show_pane_alone(agent, Component::StepLog);
            }
        });
        settle(&mut rt, 6);
        rt.update(|s, _| {
            let said = s.chat_screens.said.clone();
            assert!(s.data.asks_above(&first(), &said), "dialog: {is_dialog}");
        });
    }
}

/// Presses at each of `places` in turn, and checks after each that the
/// Work dialog is still open and the keyboard hasn't moved.
fn press_off_controls(rt: &mut Runtime<App>, places: &[(&str, [f32; 2])]) {
    let held = focus(rt);
    assert!(held.is_some(), "something in the dialog has the keyboard");
    for (place, [x, y]) in places {
        click(rt, [*x, *y, 0., 0.]);
        settle(rt, 2);
        assert!(
            matches!(
                *rt.state.windows.first().dialog,
                Some(dialog::Dialog::Work(_))
            ),
            "a press {place} closed the Work dialog"
        );
        assert_eq!(focus(rt), held, "a press {place} moved the keyboard");
    }
}

/// The point `from_bottom` points above the bottom of `rect`, halfway
/// across it.
fn above_bottom([x, y, w, h]: [f32; 4], from_bottom: f32) -> [f32; 2] {
    [x + w / 2., y + h - from_bottom]
}

// A press where the dialog has no control (the transcript's empty space,
// the side below its facts or across its step log, a fact row, the head
// and the foot) does nothing.
#[test]
fn a_press_off_every_control_leaves_the_masons_dialog_open() {
    let mut rt = window((1728., 1080.), false);
    reach(&mut rt, 0);
    assert_eq!(rt.state.work_side.tab, SideTab::Details);
    let transcript = rect_of(&rt, &pane_key(PANE)).unwrap();
    let side = rect_of(&rt, "work-side").expect("the side is open");
    let row = rect_of(&rt, "work-side-Finished").expect("a fact row");
    let [x, y, w, _] = rect_of(&rt, dialog::HEAD).unwrap();
    let head = [x + w / 2., y + 3.];
    let [x, y, w, _] = rect_of(&rt, dialog::FOOT).unwrap();
    let foot = [x + w / 2., y + 3.];
    press_off_controls(
        &mut rt,
        &[
            ("in the transcript's column", above_bottom(transcript, 8.)),
            ("below the facts", above_bottom(side, 8.)),
            ("on a fact row", above_bottom(row, row[3] / 2.)),
            ("in the head", head),
            ("in the foot", foot),
        ],
    );
    letter(&mut rt, "t");
    assert_eq!(rt.state.work_side.tab, SideTab::Steps);
    let side = rect_of(&rt, "work-side").expect("the side stays open");
    press_off_controls(
        &mut rt,
        &[("on the step log", above_bottom(side, side[3] / 2.))],
    );
}

#[test]
fn a_press_beside_a_sidekicks_tasks_leaves_its_dialog_open() {
    let mut rt = window((1728., 1080.), false);
    hit_row(&mut rt, 1);
    let [x, y, w, h] = rect_of(&rt, "work-tasks").expect("task choices");
    press_off_controls(
        &mut rt,
        &[("beside the task choices", [x + w - 40., y + h / 2.])],
    );
}

/// A call opened over a worker's transcript, as Back opens one, keeps that
/// transcript shown under the worker's own subject while the call covers
/// its reader, so the call's count and steps go on following it; once the
/// call closes, the reader shows it again by itself.
#[test]
fn a_call_over_a_workers_transcript_keeps_it_shown_as_the_workers() {
    use crate::chat::subject::Subject;
    use alfonso_core::panes::call_dialog::CallId;

    let mut rt = window((1728., 1080.), false);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    reach(&mut rt, 0);
    let (reader, session) = work::opened(&rt.state, crate::state::FIRST)
        .and_then(work::Opened::reader)
        .expect("the worker's transcript is open");
    assert_eq!(session, first());
    let worker = |rt: &Runtime<App>| {
        rt.state
            .shown_chats(crate::state::FIRST)
            .into_iter()
            .filter(|(subject, shown)| {
                *shown == session
                    && matches!(subject, Subject::Work { agent: of, .. } if *of == agent)
            })
            .map(|(subject, _)| subject.key().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(worker(&rt), [reader.key()]);
    let call = CallId {
        message: "a1".into(),
        part: 1,
    };
    rt.update(|s, tx| {
        assert!(crate::dialog::call::reopen_stored(s, &session, &call, tx));
    });
    settle(&mut rt, 3);
    let Some(dialog::Dialog::Call(opened)) = &*rt.state.windows.first().dialog else {
        panic!("the call opened over the worker's transcript")
    };
    assert_eq!(opened.worker_agent(), Some(agent.as_str()));
    assert_eq!(
        worker(&rt),
        [reader.key()],
        "the covered worker's transcript is not shown as the worker's"
    );
    key(&mut rt, Key::Escape);
    assert!(
        work::opened(&rt.state, crate::state::FIRST).is_some(),
        "the worker's reader is back on top"
    );
    assert_eq!(worker(&rt), [reader.key()]);
}
