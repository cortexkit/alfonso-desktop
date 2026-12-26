use super::*;
use crate::screen_tests::{click, labelled, rect_of, settle, top_of, window_of};
use alfonso_chat::list::sample::Sample;
use alfonso_core::model::Source;
use alfonso_core::wire::transcript;
use rune::Runtime;
use serde_json::{Value, json};

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

fn bare() -> (Runtime<App>, String) {
    let mut rt = window_of((760., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    rt.update(move |s, _| {
        s.model.source = Source::Live;
        s.data.residences.read = true;
        s.show_pane_alone(shown, Component::StepLog);
    });
    settle(&mut rt, 2);
    (rt, agent)
}

fn give_home(s: &mut App, agent: &str) -> ChatKey {
    let key = ("pi".to_string(), "recorded".to_string());
    let row = serde_json::from_value(serde_json::json!({
        "agentId": agent, "activity": "idle",
        "residence": {"harness": key.0, "session": key.1, "state": "active"},
    }))
    .unwrap();
    s.data.residences.rows.insert(agent.into(), row);
    key
}

#[test]
fn step_log_scene_lists_steps_in_order_with_the_live_header() {
    let mut rt = window_of((520., 900.));
    rt.update(|s, _| crate::live_step_log_scene(s, None));
    settle(&mut rt, 3);
    let agent = crate::rail::order(&rt.state.model, None)[0];
    let key = home(&rt.state, &agent.id).unwrap();
    let messages = rt.state.data.messages(&key, None).unwrap();
    let count = messages
        .all()
        .iter()
        .filter(|m| m.role != transcript::Role::Tool)
        .count();
    let header = count.to_string();
    assert!(
        top_of(&rt, &header).is_some(),
        "missing the header's count: {header}"
    );
    assert!(
        top_of(&rt, "newest last").is_none(),
        "the header counts beside its title, with no words at its end"
    );
    assert!(top_of(&rt, "please also check the logs").is_some());
    let reasoned = rect_of(&rt, &head_key(2, "a1")).expect("a stored step with reasoning");
    let newest = rect_of(&rt, &head_key(2, "entry-1")).expect("the newest step");
    assert!(reasoned[1] < newest[1]);
    let list = rect_of(&rt, &viewport(2, &key)).unwrap();
    assert!(
        (list[1] + list[3] - newest[1] - LOG_ROW - 1.).abs() < 1.5,
        "the short log should reach the bottom of its viewport"
    );
    assert!(
        top_of(&rt, "↑ 181k  ↓ 640").is_some(),
        "missing the joined feed row's figures"
    );
}

/// A long line of a step's output, command or thinking wraps inside its
/// box. It used to keep its own width and run past the box and out of the
/// pane.
#[test]
fn step_log_dialog_text_stays_inside_its_card_in_a_narrow_window() {
    // At the narrowest of these the sample's output lines are wider than
    // their box whatever the system's font, so they must wrap. Only the
    // boxes of running text are measured: the figures above them stand in
    // columns of fixed width, which no real pane is this narrow for.
    for width in [340., 460., 760.] {
        let mut rt = window_of((width, 900.));
        rt.update(|s, _| scene::dialog(s, "entry-1", false));
        settle(&mut rt, 4);
        let card = rect_of(&rt, "step-dialog-detail").expect("the opened step");
        let mut texts = 0;
        for el in rt.elements() {
            let boxed = ["/step-log-input-", "/step-log-output-text-"]
                .iter()
                .any(|key| el.path.contains(key));
            if el.exiting || el.text.is_none() || !boxed {
                continue;
            }
            texts += 1;
            let shown = el
                .text
                .as_deref()
                .map(|t| t.chars().take(40).collect::<String>());
            assert!(
                el.rect[0] + el.rect[2] <= card[0] + card[2] + 0.5,
                "at {width} wide, text runs {} past its card: {shown:?}",
                el.rect[0] + el.rect[2] - card[0] - card[2],
            );
            // An element can keep its place in the card while the lines
            // laid out in it are wider than it is: those are what ran out.
            let lines = el.text_size.map_or(0., |[wide, _]| wide);
            let room = el.rect[2] - el.inset[0] - el.inset[2];
            assert!(
                lines <= room + 0.5,
                "at {width} wide, lines {lines} wide are laid out in {room}: {shown:?}"
            );
        }
        assert!(texts >= 2, "the step's input and output were drawn");
    }
}

/// The usage rows are joined once for a chat while the step feed stands,
/// however often the view runs. Any change in the window runs it again, a
/// key press in a text field included.
#[test]
fn the_step_rows_are_joined_once_per_change_of_the_feed() {
    let mut rt = window_of((520., 900.));
    rt.update(|s, _| crate::live_step_log_scene(s, None));
    settle(&mut rt, 3);
    let joins = |rt: &Runtime<App>| rt.state.panes.step_log.0.joins.get();
    let first = joins(&rt);
    assert!(first >= 1, "the log joined no rows");
    for _ in 0..5 {
        rt.update(|s, _| *s.windows.first_mut().pane_letters = !*s.windows.first().pane_letters);
        settle(&mut rt, 1);
    }
    assert_eq!(joins(&rt), first, "an unchanged feed was joined again");
    rt.update(|s, _| s.data.steps.revision += 1);
    settle(&mut rt, 2);
    assert_eq!(joins(&rt), first + 1, "a changed feed was not joined again");
    assert!(
        top_of(&rt, "↑ 181k  ↓ 640").is_some(),
        "the kept rows lost the step's figures"
    );
}

#[test]
fn step_speed_log_keeps_figures_in_place_and_opens_all_three_facts() {
    use alfonso_core::wire::{decode, steps::Event};

    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| scene::estimated_step_log_scene(s, None));
    let [fast, standard, unconfirmed] = scene::ESTIMATED;
    let figures = format!("step-log-figures-2-{fast}");
    let suffix = |id| format!("step-log-speed-2-{id}");
    wait_for(&mut rt, "the step's figures did not draw", |rt| {
        rect_of(rt, &figures).is_some()
    });
    let before = rect_of(&rt, &figures);
    assert!(rect_of(&rt, &suffix(fast)).is_none());
    rt.update(|s, _| {
        let feed = scene::speed_feed();
        s.data
            .steps
            .apply(Event::Reply(decode(feed.to_string().as_bytes()).unwrap()));
    });
    wait_for(&mut rt, "the later speed report did not draw", |rt| {
        rect_of(rt, &suffix(fast)).is_some()
    });
    assert_eq!(rect_of(&rt, &figures), before);
    assert!(rect_of(&rt, &suffix(standard)).is_none());
    assert!(rect_of(&rt, &suffix(unconfirmed)).is_none());

    for (id, expected) in [
        (fast, "Fast"),
        (standard, "Fast asked for, Standard used"),
        (unconfirmed, "Fast asked for"),
    ] {
        let row = rect_of(&rt, &head_key(2, id)).unwrap();
        click(&mut rt, row);
        wait_for(&mut rt, "the step's Speed fact did not draw", |rt| {
            rt.elements().iter().any(|el| {
                !el.exiting
                    && el.path.contains("step-dialog-detail")
                    && el.text.as_deref() == Some(expected)
            })
        });
        assert!(top_of(&rt, "Speed").is_some());
        assert_eq!(
            top_of(&rt, "The provider didn't say which speed it used.").is_some(),
            id == unconfirmed
        );
        press(&mut rt, Key::Escape);
        wait_for(&mut rt, "the step dialog did not close", |rt| {
            rect_of(rt, "step-dialog-detail").is_none()
        });
    }
}

#[test]
fn only_the_session_whose_counts_changed_builds_the_step_log() {
    use alfonso_core::wire::{decode, steps::Event};
    use serde_json::{Value, json};

    let mut rt = window_of((520., 900.));
    rt.update(|s, _| crate::live_step_log_scene(s, None));
    settle(&mut rt, 3);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let key = home(&rt.state, &agent).unwrap();
    let build_count = || crate::screen_tests::pane_cells::builds_of(2);
    let initial = build_count();
    assert!(
        top_of(&rt, "↑ 181k  ↓ 640").is_some(),
        "the log has counts when it first mounts"
    );
    let pin: Value = serde_json::from_str(include_str!(
        "../../../fixtures/usage-steps-v1/reply-page.json"
    ))
    .unwrap();
    for own in [false, true] {
        let mut row = pin["rows"][0].clone();
        row["harness"] = json!(key.0);
        row["session"] = json!(if own { &key.1 } else { "another-session" });
        row["step_ref"] = json!(if own { "c0000101" } else { "another-step" });
        row["message_id"] = json!("entry-1");
        row["output"] = json!(730);
        let reply = decode(
            json!({"result": {"rows": [row], "through": pin["through"]}})
                .to_string()
                .as_bytes(),
        )
        .unwrap();
        rt.update(move |s, _| {
            s.data.steps.apply(Event::Reply(reply));
        });
        let expected = if own {
            "↑ 181k  ↓ 730"
        } else {
            "↑ 181k  ↓ 640"
        };
        settle(&mut rt, 2);
        assert!(
            top_of(&rt, expected).is_some(),
            "did not show {expected} after own session: {own}"
        );
        assert_eq!(
            build_count() - initial,
            usize::from(own),
            "step log builds after own session: {own}"
        );
    }
}

/// Where the keyboard lands when a step opens from the log: on the dialog's
/// surface, which takes its arrow keys.
#[test]
fn step_opening_focus() {
    let mut rt = window_of((760., 900.));
    rt.update(|s, tx| {
        crate::live_step_log_scene(s, None);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    assert!(matches!(
        *rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Step(_))
    ));
    rt.update(|_, tx| assert_eq!(tx.focused(), Some(crate::dialog::SURFACE)));
}

/// Going back to a step reopens the dialog on the step the person had
/// picked with the arrows, not the one it first opened on.
#[test]
fn back_reopens_the_step_dialog_on_the_picked_step() {
    let mut rt = window_of((760., 900.));
    rt.update(|s, tx| {
        crate::live_step_log_scene(s, None);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    let picked = |rt: &Runtime<App>| match rt.state.place().dialogs.last() {
        Some(alfonso_core::history::Shown::Step(step)) => Some(step.pick.clone()),
        _ => None,
    };
    let origin = picked(&rt).expect("the step dialog opened");
    press(&mut rt, Key::Up);
    settle(&mut rt, 2);
    let moved = picked(&rt);
    assert!(moved.is_some() && moved.as_deref() != Some(origin.as_str()));
    press(&mut rt, Key::Escape);
    settle(&mut rt, 2);
    assert!(rt.state.windows.first().dialog.is_none());
    crate::screen_tests::go_in_history(&mut rt, false);
    assert_eq!(
        picked(&rt),
        moved,
        "Back did not reopen the step dialog on the picked step"
    );
}

#[test]
fn step_log_dialog_enter_opens_and_o_shows_the_pinned_output_whole() {
    let mut rt = window_of((760., 900.));
    rt.update(|s, tx| {
        crate::live_step_log_scene(s, None);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 2);
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    let input = "{\n  \"command\": \"cargo test --workspace\"\n}";
    assert!(
        top_of(&rt, input).is_some(),
        "the pinned input is shown verbatim, laid out as JSON"
    );
    let output = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .filter_map(|node| node.text)
            .find(|text| text.starts_with("test result 00000: "))
            .expect("the pinned output is drawn")
    };
    let preview = output(&rt);
    assert_eq!(preview.lines().count(), 12);
    assert_eq!(
        preview.lines().last(),
        Some("test result 00011: ok, 0 failed, 12 passed ...")
    );
    assert!(rt.elements().iter().any(|node| {
        node.label
            .as_deref()
            .is_some_and(|label| label.starts_with("Show all 2000 lines ·"))
    }));
    press(&mut rt, Key::Text("o".into()));
    let whole = output(&rt);
    assert_eq!(whole.len(), 94_000);
    assert_eq!(
        whole.lines().last(),
        Some("test result 01999: ok, 0 failed, 12 passed ...")
    );
    press(&mut rt, Key::Text("o".into()));
    assert_eq!(output(&rt), preview);
    press(&mut rt, Key::Escape);
    assert!(top_of(&rt, input).is_none(), "the step dialog closed");
}

#[test]
fn step_log_dialog_click_opens_and_copy_id_works() {
    let mut rt = window_of((760., 900.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| crate::live_step_log_scene(s, None));
    settle(&mut rt, 3);
    let head = head_key(2, "entry-1");
    let hit = rect_of(&rt, &head).unwrap();
    click(&mut rt, hit);
    assert!(
        rect_of(&rt, "step-dialog").is_some(),
        "a row press opens the dialog"
    );
    assert!(top_of(&rt, "23 of 23").is_some());
    press(&mut rt, Key::Text("c".into()));
    assert_eq!(
        clipboard.content().as_ref().map(|c| c.text()),
        Some("entry-1")
    );
    clipboard.set_text("something else");
    click_copy_id(&mut rt);
    assert_eq!(clipboard.content().unwrap().text(), "entry-1");
}

fn click_copy_id(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.scroll_to_bottom_instant("step-dialog-detail"));
    rt.frame(0.);
    let copy = labelled(rt, "Copy id").expect("the step has a Copy id button");
    let [x, y, w, h] = rect_of(rt, "step-dialog-detail").unwrap();
    assert!(
        copy[0] >= x && copy[1] >= y && copy[0] + copy[2] <= x + w && copy[1] + copy[3] <= y + h,
        "the Copy id button is in view: {copy:?}"
    );
    click(rt, copy);
}

#[test]
fn step_log_distinguishes_no_session_from_an_unread_chat() {
    let (mut rt, agent) = bare();
    assert!(top_of(&rt, "This Fonso has no session to read.").is_some());
    rt.update(move |s, _| {
        give_home(s, &agent);
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, "Reading the chat…").is_some());
    assert!(top_of(&rt, "No messages in this chat.").is_none());
}

/// The recorded chat's first reply, once for each number. Their ordinals begin
/// at the first number, so a page that begins above one goes on above.
fn recorded_page(range: std::ops::RangeInclusive<u64>) -> Value {
    let page: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/phone-reader-live-ids-v3/09-page-run-ended.json"
    ))
    .unwrap();
    let rows = page["result"]["messages"].as_array().unwrap();
    let example = rows.iter().find(|row| row["role"] == "assistant").unwrap();
    let above = (*range.start() > 1).then_some(*range.start());
    let messages: Vec<Value> = range
        .map(|n| {
            let mut message = example.clone();
            message["messageId"] = json!(format!("m{n}"));
            message["ordinal"] = json!(n);
            message
        })
        .collect();
    json!({"messages": messages, "nextBeforeOrdinal": above})
}

/// A window whose step log has `page`, and the chat as one that can go on.
fn with_page(page: &Value) -> (Runtime<App>, ChatKey, Sample) {
    let (mut rt, agent) = bare();
    let sample = Sample::of_page(page);
    let mut key = ChatKey::default();
    rt.update(|s, tx| {
        key = give_home(s, &agent);
        s.data.hold_chat_list(&key, &sample);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 6);
    (rt, key, sample)
}

/// Whether what the window's lists of steps say has older ones read.
fn asks_older(rt: &mut Runtime<App>, key: &ChatKey) -> bool {
    let mut asks = false;
    rt.update(|s, _| {
        let said = s.chat_screens.said.clone();
        asks = s.data.asks_above(key, &said);
    });
    asks
}

#[test]
fn step_log_at_the_newest_does_not_ask_for_older_messages() {
    let (mut rt, key, _) = with_page(&recorded_page(201..=320));
    assert!(rect_of(&rt, &row_key(2, "m320")).is_some());
    let messages = rt.state.data.messages(&key, None).unwrap();
    assert_eq!(messages.above(), Edge::More);
    let newest = messages.entries_of("m320").unwrap().1.to_owned();
    assert!(!asks_older(&mut rt, &key), "the tail asked for older steps");
    // It says what it has in sight all the same: a gap there is read.
    let (_, _, sees) = &rt.state.chat_screens.said[0];
    assert!(sees.at_end);
    assert_eq!(sees.between.as_ref().unwrap().1, newest);
}

#[test]
fn step_log_mounts_only_a_window_of_a_long_chat_and_reads_near_the_top() {
    let (mut rt, key, _) = with_page(&recorded_page(2_001..=2_600));
    let mounted = rt
        .elements()
        .into_iter()
        .filter(|element| {
            element
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("step-log-row-2-"))
                && !element.exiting
        })
        .count();
    println!("Step log mounted {mounted} of 600 rows at the tail");
    assert!((2..150).contains(&mounted));
    assert!(rect_of(&rt, &row_key(2, "m2600")).is_some());
    assert!(rect_of(&rt, &row_key(2, "m2001")).is_none());
    assert!(!asks_older(&mut rt, &key));
    press(&mut rt, Key::Home);
    settle(&mut rt, 6);
    assert!(rect_of(&rt, &row_key(2, "m2001")).is_some());
    assert!(asks_older(&mut rt, &key));
}

#[test]
fn step_log_at_the_top_asks_for_nothing_if_there_is_no_older_page() {
    let (mut rt, key, _) = with_page(&recorded_page(1..=120));
    press(&mut rt, Key::Home);
    settle(&mut rt, 6);
    assert!(rect_of(&rt, &row_key(2, "m1")).is_some());
    assert!(!asks_older(&mut rt, &key));
}

#[test]
fn a_short_step_log_has_older_steps_read_until_it_is_full_or_whole() {
    for last in [recorded_page(101..=219), recorded_page(1..=119)] {
        let first = last["messages"][0]["ordinal"].as_u64().unwrap();
        let end = first + 119;
        let (mut rt, key, mut sample) = with_page(&recorded_page(end + 2..=end + 3));
        for reply in [recorded_page(end..=end + 1), last] {
            assert!(asks_older(&mut rt, &key));
            rt.update(|s, _| {
                s.data.hear_chat_list(&key, &sample.reads_above(&reply));
            });
            settle(&mut rt, 6);
        }
        assert!(!asks_older(&mut rt, &key), "from {first}");
        assert!(rect_of(&rt, &row_key(2, &format!("m{}", end + 3))).is_some());
        assert!(
            rect_of(&rt, &row_key(2, &format!("m{first}"))).is_none(),
            "the new steps fill the viewport"
        );
    }
}

/// Steps that come above those in sight, or at the chat's end, leave every row
/// in sight where it is on the screen, in the log as in the dialog's list.
#[test]
fn steps_that_join_a_log_move_no_row_in_sight() {
    for in_dialog in [false, true] {
        let (mut rt, key, mut sample) = with_page(&recorded_page(201..=320));
        press(&mut rt, Key::Home);
        press(&mut rt, Key::Down);
        if in_dialog {
            press(&mut rt, Key::Enter);
        }
        settle(&mut rt, 6);
        let row = |n: u64| match in_dialog {
            true => format!("step-dialog-row-m{n}"),
            false => head_key(2, &format!("m{n}")),
        };
        // The lower edge of each row. The upper one of the first can move, as
        // the line that names its day goes.
        let feet = |rt: &Runtime<App>| {
            let rects = [201, 202, 210].map(|n| rect_of(rt, &row(n)));
            rects.map(|rect| rect.map(|rect| rect[1] + rect[3]).expect("it is in sight"))
        };
        let before = feet(&rt);
        assert!(asks_older(&mut rt, &key), "in the dialog: {in_dialog}");
        let above = recorded_page(101..=200);
        rt.update(|s, _| s.data.hear_chat_list(&key, &sample.reads_above(&above)));
        for _ in 0..6 {
            rt.frame(0.);
            assert_eq!(feet(&rt), before, "older steps, in the dialog: {in_dialog}");
        }
        assert!(
            rt.state
                .data
                .messages(&key, None)
                .unwrap()
                .message("m101")
                .is_some()
        );
        let newer = recorded_page(321..=330);
        let newer = newer["messages"].as_array().unwrap().clone();
        rt.update(|s, _| s.data.hear_chat_list(&key, &sample.stores(&newer)));
        for _ in 0..6 {
            rt.frame(0.);
            assert_eq!(feet(&rt), before, "newer steps, in the dialog: {in_dialog}");
        }
    }
}

/// A step that has just begun is in the log like any other. Its row stays when
/// the step is stored, also under another name.
#[test]
fn a_step_shows_from_its_beginning_and_is_asked_for_whole_once_stored() {
    let (mut rt, key, mut sample) = with_page(&recorded_page(1..=20));
    let count = |rt: &Runtime<App>| rt.state.data.messages(&key, None).unwrap().all().len();
    let step = |done: bool| {
        let mut call = json!({"type": "tool", "tool": "bash", "callId": "c21",
            "arguments": "{\"command\":\"ls\"}", "startedAtMs": 1});
        let mut row = json!({"messageId": "m21", "role": "assistant"});
        if done {
            call["finishedAtMs"] = json!(2);
            call["outputBytes"] = json!(3);
            row["ordinal"] = json!(21);
        }
        row["parts"] = json!([call]);
        row
    };
    rt.update(|s, _| s.data.hear_chat_list(&key, &sample.writes(&step(false))));
    settle(&mut rt, 3);
    assert_eq!(count(&rt), 21);
    let head = rect_of(&rt, &head_key(2, "m21")).expect("the running step has a row");
    click(&mut rt, head);
    settle(&mut rt, 3);
    let read = |rt: &Runtime<App>| rt.state.data.exact_steps.of(&key, "m21").is_some();
    assert!(!read(&rt), "it has no number to be asked for by yet");
    rt.update(|s, _| s.data.hear_chat_list(&key, &sample.stores(&[step(true)])));
    settle(&mut rt, 3);
    assert_eq!(count(&rt), 21);
    assert!(
        read(&rt),
        "the open step is asked for whole once it is stored"
    );
}

const LONG_LOG_SIZE: (f32, f32) = (1728., 1080.);
const LONG_LOG_ROWS: u64 = 400;

fn long_log(size: (f32, f32)) -> (Runtime<App>, ChatKey) {
    let mut rt = window_of(size);
    rt.check_live_only(false);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let page = Sample::of_page(&recorded_page(1..=LONG_LOG_ROWS));
    let mut key = ChatKey::default();
    rt.update(|s, tx| {
        s.windows.get_mut(tx.window_key()).gate.look_only();
        s.model.source = Source::Live;
        s.show_pane_alone(agent.clone(), Component::StepLog);
        key = give_home(s, &agent);
        s.data.hold_chat_list(&key, &page);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 6);
    (rt, key)
}

fn log_wheel(rt: &mut Runtime<App>, key: &ChatKey, delta: f32) {
    let [x, y, w, h] = rect_of(rt, &viewport(2, key)).unwrap();
    rt.wheel(x + w / 2., y + h / 2., delta);
    rt.frame(0.);
}

fn log_rows(rt: &Runtime<App>) -> Vec<(u64, [f32; 4])> {
    let mut rows: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|e| {
            let n = e
                .key
                .as_deref()?
                .strip_prefix("step-log-row-2-m")?
                .parse::<u64>()
                .ok()?;
            (!e.exiting).then_some((n, e.rect))
        })
        .collect();
    rows.sort_by_key(|&(n, _)| n);
    rows
}

fn covered_log(rt: &Runtime<App>, key: &ChatKey) -> Vec<u64> {
    let [_, y, _, h] = rect_of(rt, &viewport(2, key)).unwrap();
    let foot = y + h;
    let mut edge = y;
    let mut visible = Vec::new();
    for (n, [_, top, _, height]) in log_rows(rt) {
        if top >= foot || top + height <= y {
            continue;
        }
        assert!(top <= edge + 1., "blank {edge}..{top} before step {n}");
        edge = edge.max(top + height);
        visible.push(n);
    }
    assert!(edge >= foot - 1., "blank {edge}..{foot} at the log's foot");
    visible
}

#[test]
fn step_log_builds_at_most_one_viewport_of_rows_away_from_the_end() {
    let (mut rt, key) = long_log(LONG_LOG_SIZE);
    let height = rect_of(&rt, &viewport(2, &key)).unwrap()[3];
    log_wheel(&mut rt, &key, 4. * height);
    settle(&mut rt, 8);
    rt.state.panes.step_log.0.built_rows.set(0);
    rt.update(|_, _| {});
    rt.frame(0.);
    let built = rt.state.panes.step_log.0.built_rows.get();
    let elements = rt.elements();
    let pane_key = pane_key(2);
    let pane = elements
        .iter()
        .find(|e| e.key.as_deref() == Some(&pane_key))
        .unwrap();
    let mounted = elements
        .iter()
        .filter(|e| {
            e.path == pane.path
                || e.path
                    .strip_prefix(&pane.path)
                    .is_some_and(|rest| rest.starts_with('/'))
        })
        .count();
    // Closed rows have one fixed-height line and a one-point divider.
    let bound = (height / (LOG_ROW + 1.)).ceil() as usize + 1;
    println!(
        "step log: {built} row builds, {mounted} mounted elements, viewport {height}, bound {bound}"
    );
    assert!(
        (1..=bound).contains(&built),
        "built {built} steps, expected 1–{bound}"
    );
}

#[test]
fn a_step_log_at_its_end_builds_only_the_rows_in_sight() {
    // A short window, so that fewer steps fit than the 32 Rune keeps built
    // at a list's end when the list doesn't say how many it wants.
    let (mut rt, key) = long_log((1728., 600.));
    let height = rect_of(&rt, &viewport(2, &key)).unwrap()[3];
    let visible = covered_log(&rt, &key);
    assert!(
        visible.contains(&LONG_LOG_ROWS),
        "the log did not open at its end: steps {visible:?} are in sight"
    );
    rt.state.panes.step_log.0.built_rows.set(0);
    rt.update(|s, _| {
        // A pane whose data did not change is not built again, and would
        // build no rows here. A mutable borrow of the messages counts as
        // a change though it changes nothing, so the next frame builds the
        // pane and the rows counted are a real build's.
        ShownBy::apply_key(&mut s.data.chat_messages, &key, |_| true);
    });
    rt.frame(0.);
    let built = rt.state.panes.step_log.0.built_rows.get();
    let bound = (height / (LOG_ROW + 1.)).ceil() as usize + 1;
    assert!(
        bound < 32,
        "{bound} steps would pass with Rune's own 32 too; use a shorter window"
    );
    println!("step log at its end: {built} row builds, viewport {height}, bound {bound}");
    assert!(
        (1..=bound).contains(&built),
        "built {built} steps at the end, expected 1–{bound}"
    );
}

#[test]
fn a_large_wheel_move_both_ways_fills_the_step_log_in_its_frame() {
    let (mut rt, key) = long_log(LONG_LOG_SIZE);
    let h = rect_of(&rt, &viewport(2, &key)).unwrap()[3];
    let delta = 2.5 * h;
    log_wheel(&mut rt, &key, 4. * h);
    let mut before = covered_log(&rt, &key);
    for direction in [1., -1.] {
        log_wheel(&mut rt, &key, direction * delta);
        let after = covered_log(&rt, &key);
        if direction > 0. {
            assert!(after.last().unwrap() < before.first().unwrap());
        } else {
            assert!(after.first().unwrap() > before.last().unwrap());
        }
        before = after;
    }
}

#[test]
fn step_log_dialog_opening_keeps_the_reader_and_the_row_in_place() {
    let (mut rt, key) = long_log(LONG_LOG_SIZE);
    let [_, top, _, h] = rect_of(&rt, &viewport(2, &key)).unwrap();
    log_wheel(&mut rt, &key, 4. * h);
    let visible = covered_log(&rt, &key);
    let anchor = head_key(2, &format!("m{}", visible[1]));
    let opened_id = format!("m{}", visible[visible.len() / 2]);
    let head = head_key(2, &opened_id);
    let before = rect_of(&rt, &head).unwrap();
    let before_anchor = rect_of(&rt, &anchor).unwrap()[1];
    assert!(before[1] > top && before[1] + before[3] < top + h);
    click(&mut rt, before);
    assert!(rect_of(&rt, "step-dialog").is_some());
    let height = rect_of(&rt, &row_key(2, &opened_id)).unwrap()[3];
    assert_eq!(height, LOG_ROW + 1., "opening the step grew its row");
    press(&mut rt, Key::Escape);
    assert!((rect_of(&rt, &head).unwrap()[1] - before[1]).abs() < 1.);
    assert!((rect_of(&rt, &anchor).unwrap()[1] - before_anchor).abs() < 1.);
    covered_log(&rt, &key);
}

#[test]
fn step_pick_keys_build_and_mark_their_unmounted_destinations_in_the_key_frame() {
    let (mut rt, key) = long_log(LONG_LOG_SIZE);
    for (keypress, picked, reached) in [
        (Key::Home, LONG_LOG_ROWS, 1),
        (Key::End, 1, LONG_LOG_ROWS),
        (Key::Up, 201, 200),
        (Key::Down, 200, 201),
        (Key::Left, 201, 200),
        (Key::Right, 200, 201),
        (Key::Text("h".into()), 201, 200),
        (Key::Text("j".into()), 200, 201),
        (Key::Text("k".into()), 201, 200),
        (Key::Text("l".into()), 200, 201),
    ] {
        let id = format!("m{reached}");
        let head = head_key(2, &id);
        rt.update(|s, tx| {
            tx.scroll_to_bottom_instant(viewport(2, &key));
            let own = &mut s.windows.first_mut().panes.step_log;
            own.stage(2, &key, format!("m{picked}"), false);
        });
        rt.frame(0.);
        if keypress == Key::End {
            press(&mut rt, Key::Home);
        }
        assert!(
            rect_of(&rt, &head).is_none(),
            "{keypress:?} target already built"
        );
        press(&mut rt, keypress.clone());
        assert!(
            covered_log(&rt, &key).contains(&reached),
            "{keypress:?} did not show {id}"
        );
        let element = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(&head))
            .unwrap();
        assert_eq!(
            element.fill, rt.state.palette.neutral_wash,
            "{keypress:?} did not mark {id}"
        );
    }
}

/// A file a step carried opens in the reader when the chat's host stores its
/// bytes, by the chat and the checksum, as its chip does in the chat. A file
/// that has only a description is not a button.
#[test]
fn step_log_dialog_a_stored_file_opens_in_the_reader_and_a_described_one_does_not() {
    use alfonso_core::history::Document;

    let digest = "a".repeat(64);
    let mut page = recorded_page(1..=1);
    let parts = page["messages"][0]["parts"].as_array_mut().unwrap();
    parts.push(
        json!({"type": "file", "filename": "survey.txt", "mime": "text/plain",
        "sha256": digest}),
    );
    parts.push(json!({"type": "file", "filename": "only-a-description.txt", "mime": "text/plain"}));
    let (mut rt, chat, _) = with_page(&page);
    let head = rect_of(&rt, &head_key(2, "m1")).expect("the step's row");
    click(&mut rt, head);
    settle(&mut rt, 3);
    let chip = |rt: &Runtime<App>, at: usize| {
        let key = format!("step-log-files-2-m1-file-{at}");
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(&key))
            .unwrap_or_else(|| panic!("no chip {key}"))
    };

    let described = chip(&rt, 1);
    assert_ne!(described.role, "button");
    assert!(!described.focusable);
    click(&mut rt, described.visible);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Step(_))
    ));
    assert!(rt.state.documents.reads.is_empty());

    let stored = chip(&rt, 0);
    assert_eq!(stored.role, "button");
    assert_eq!(stored.label.as_deref(), Some("Open survey.txt"));
    assert!(stored.focusable);
    click(&mut rt, stored.visible);
    settle(&mut rt, 3);
    assert!(
        matches!(
            &*rt.state.windows.first().dialog,
            Some(crate::dialog::Dialog::Document(_))
        ),
        "the reader did not open"
    );
    let want = Document::ChatFile {
        chat,
        sha256: digest,
        name: "survey.txt".into(),
        mime: Some("text/plain".into()),
    };
    assert_eq!(rt.state.documents.reads.last(), Some(&want));
}

/// Spending Tracker's pinned stopped steps in the log: each closed row
/// marks an estimated figure with "≈" and says "about" to a screen
/// reader, as the card beside a hovered row does, and a step opened with
/// the keys says what its estimate came from.
#[test]
fn estimated_steps_read_as_approximate_closed_hovered_and_opened() {
    let mut rt = window_of((760., 900.));
    rt.update(|s, tx| {
        scene::estimated_step_log_scene(s, None);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    let spoken = |rt: &Runtime<App>, figures: &str| {
        rt.elements()
            .into_iter()
            .filter(|el| !el.exiting && el.text.as_deref() == Some(figures))
            .map(|el| el.label.unwrap_or_default())
            .collect::<Vec<_>>()
    };
    let closed = [
        ("↑ 84  ↓ 12", "84 in, 12 out"),
        ("↑ 84  ↓ ≈12", "84 in, about 12 out"),
        ("↑ ≈64  ↓ —", "about 64 in, — out"),
    ];
    for (figures, label) in closed {
        assert_eq!(spoken(&rt, figures), [label], "the closed row {figures}");
    }
    // The dot's tip has no cache read to share out of an estimate.
    let tips: Vec<_> = rt
        .elements()
        .into_iter()
        .filter_map(|el| el.help.filter(|help| help.starts_with("Cache ")))
        .collect();
    assert_eq!(tips, ["Cache cannot be judged: — read from cache"; 3]);

    let key = scene::chat_key();
    rt.update(move |s, _| scene::stage_preview(s, 2, &key, scene::ESTIMATED[2]));
    settle(&mut rt, 3);
    assert_eq!(
        spoken(&rt, closed[2].0),
        [closed[2].1; 2],
        "the hovered row's card says its figures as its row does"
    );

    // The newest step is the one whose output was estimated.
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    settle(&mut rt, 2);
    for words in [
        "Stopped",
        "about 12",
        "reasoning not reported",
        "Cannot be judged",
        "Output estimated from what streamed before the reply stopped.",
    ] {
        assert!(
            top_of(&rt, words).is_some(),
            "the opened step lacks {words}"
        );
    }
    assert!(top_of(&rt, "Input estimated from the request that was sent.").is_none());
    assert!(
        top_of(&rt, "Cannot be judged · Cannot be judged").is_none(),
        "an unknown verdict is said once"
    );
    assert!(
        spoken(&rt, closed[1].0).contains(&closed[1].1.to_string()),
        "the dialog's head says its figures in words"
    );
}

/// An opened crash says its estimated input as "about", leaves out the share of
/// an estimate and keeps the note beside its missing output. The notes stand on
/// one line at the reference sizes, and wrap inside the card at the window's
/// smallest.
#[test]
fn an_opened_estimate_keeps_its_notes_inside_the_card_at_every_width() {
    for (width, height) in [(720., 480.), (980., 640.), (1280., 800.)] {
        let mut rt = window_of((width, height));
        rt.update(|s, _| scene::estimated_dialog(s, 2));
        settle(&mut rt, 4);
        let at = format!("at {width}×{height}");
        for words in [
            "Interrupted",
            "Input estimated from the request that was sent.",
        ] {
            assert!(top_of(&rt, words).is_some(), "{at}: lacks {words}");
        }
        let drawn = |words: &str| {
            rt.elements()
                .into_iter()
                .filter(|el| !el.exiting && el.text.as_deref() == Some(words))
                .count()
        };
        assert_eq!(drawn("about 64"), 2, "{at}: the prompt and its input");
        assert_eq!(drawn("100.0%"), 0, "{at}: a share of an estimate");
        assert_eq!(
            drawn("Output estimated from what streamed before the reply stopped."),
            0
        );
        let card = rect_of(&rt, "step-dialog-detail").expect("the opened step");
        let note = rt
            .elements()
            .into_iter()
            .find(|el| !el.exiting && el.text.as_deref() == Some("reasoning not reported"))
            .unwrap_or_else(|| panic!("{at}: the note beside the missing output"));
        assert!(
            note.rect[0] + note.rect[2] <= card[0] + card[2] + 0.5,
            "{at}: the note runs past its card"
        );
        let [wide, tall] = note.text_size.expect("the note is laid out");
        assert!(wide <= note.rect[2] + 0.5, "{at}: the note's lines run out");
        if width >= 980. {
            assert!(tall < 2. * 12., "{at}: the note wrapped onto {tall} points");
        }
    }
}

#[test]
fn kept_rows_step_log() {
    use crate::screen_tests::kept_rows::measure;

    let (mut rt, key) = long_log(LONG_LOG_SIZE);
    assert!(rect_of(&rt, &row_key(2, "m1")).is_none());
    assert!(rect_of(&rt, &row_key(2, &format!("m{LONG_LOG_ROWS}"))).is_some());
    let count = |s: &App| s.panes.step_log.0.built_rows.get();
    let rows = measure(&mut rt, "step log", Some(2), count);
    let before = count(&rt.state);
    rt.update(|s, _| {
        let page = Sample::of_page(&recorded_page(1..=LONG_LOG_ROWS + 1));
        s.data.hold_chat_list(&key, &page);
    });
    settle(&mut rt, 4);
    assert!(count(&rt.state) > before);
    assert!(rect_of(&rt, &row_key(2, &format!("m{}", LONG_LOG_ROWS + 1))).is_some());
    rows.assert_kept();
}

#[test]
fn look_only_step_log_copy_id_button_leaves_the_clipboard_alone() {
    let mut rt = window_of((760., 900.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| {
        crate::live_step_log_scene(s, None);
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 3);
    let head = head_key(2, "entry-1");
    let hit = rect_of(&rt, &head).unwrap();
    click(&mut rt, hit);
    click_copy_id(&mut rt);
    assert_eq!(
        clipboard.content().unwrap().text(),
        "unchanged",
        "the look-only window replaced the clipboard"
    );
}

#[test]
fn look_only_step_log_copy_key_leaves_the_clipboard_alone() {
    let mut rt = window_of((760., 900.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| {
        crate::live_step_log_scene(s, None);
        s.windows.first_mut().gate.look_only();
    });
    settle(&mut rt, 3);
    let head = head_key(2, "entry-1");
    let hit = rect_of(&rt, &head).unwrap();
    click(&mut rt, hit);
    assert!(
        labelled(&rt, "Copy id").is_some(),
        "a row press opens it and picks its step"
    );
    press(&mut rt, Key::Text("c".into()));
    assert_eq!(
        clipboard.content().unwrap().text(),
        "unchanged",
        "the look-only window replaced the clipboard"
    );
}

fn wait_for(rt: &mut Runtime<App>, message: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if ready(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(ready(rt), "{message}");
}

fn over(rt: &mut Runtime<App>, key: &str) -> [f32; 4] {
    let rect @ [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("missing {key}"));
    rt.pointer_move(x + w * 0.6, y + h / 2.);
    rt.frame(0.);
    rect
}

#[test]
fn step_log_preview_waits_for_the_pointer_to_rest() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_step_log_scene(s, None);
        s.windows.first_mut().gate.look_only();
    });
    let target = head_key(2, "a3");
    wait_for(&mut rt, "the step log rows did not draw", |rt| {
        rect_of(rt, &target).is_some()
    });
    let row = over(&mut rt, &target);
    assert!(
        rect_of(&rt, "step-preview").is_none(),
        "preview appeared before the hover delay"
    );
    rt.frame(0.25);
    assert!(
        rect_of(&rt, "step-preview").is_none(),
        "preview appeared before the hover delay"
    );
    wait_for(&mut rt, "the preview never appeared", |rt| {
        rect_of(rt, "step-preview").is_some()
    });
    let [x, y, w, h] = rect_of(&rt, "step-preview").unwrap();
    assert!(x >= 0. && y >= 0. && x + w <= 900. && y + h <= row[1]);
    assert!(top_of(&rt, "Click to open the step").is_some());
    assert!(!rt.a11y_json().contains("Click to open the step"));
    rt.pointer_move(1., 1.);
    wait_for(&mut rt, "the preview stayed after leaving the row", |rt| {
        rect_of(rt, "step-preview").is_none()
    });
}

#[test]
fn step_log_preview_does_not_follow_the_pointer_down_the_work_list() {
    use crate::dialog::work::{PANE, scene};

    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| scene::show(s, "steps"));
    let target = head_key(PANE, "a3");
    wait_for(&mut rt, "the delegated Steps did not draw", |rt| {
        rect_of(rt, &target).is_some()
    });
    for id in ["u1", "a1", "a3"] {
        over(&mut rt, &head_key(PANE, id));
        rt.frame(0.2);
        assert!(
            rect_of(&rt, "step-preview").is_none(),
            "a preview flashed over {id}"
        );
    }
    wait_for(
        &mut rt,
        "the preview never appeared after the pointer stopped",
        |rt| rect_of(rt, "step-preview").is_some(),
    );
    let [left, ..] = rect_of(&rt, "work-side").unwrap();
    let [x, y, w, h] = rect_of(&rt, "step-preview").unwrap();
    assert!(x >= 0. && x + w <= left && y >= 0. && y + h <= 1000.);
    let row = rect_of(&rt, &target).unwrap();
    click(&mut rt, row);
    wait_for(
        &mut rt,
        "clicking delegated Steps did not open the step dialog",
        |rt| rect_of(rt, "step-dialog-row-a3").is_some(),
    );
    assert!(rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.starts_with("Mason · "))
    }));
    assert!(rt.a11y_json().contains("Step details"));
    assert!(rect_of(&rt, "step-preview").is_none());
    press(&mut rt, Key::Up);
    assert!(rect_of(&rt, &format!("step-log-input-{PANE}-a1-1")).is_some());
}

/// Whether the step dialog's list marks step `id` as picked. A step that
/// opens a day has that day's line over it in the same list row, so the
/// pick is carried by the row's own element or the step's line inside it.
fn picked_in_dialog(rt: &Runtime<App>, id: &str) -> bool {
    let elements = rt.elements();
    let key = format!("step-dialog-row-{id}");
    elements
        .iter()
        .filter(|row| row.key.as_deref() == Some(&key) && !row.exiting)
        .any(|row| {
            let inside = format!("{}/", row.path);
            elements.iter().any(|e| {
                e.item_selected && !e.exiting && (e.path == row.path || e.path.starts_with(&inside))
            })
        })
}

#[test]
fn step_log_dialog_esc_restores_focus_to_the_origin_row() {
    use crate::dialog::work::{PANE, scene};

    for pane in [2, PANE] {
        let mut rt = window_of((1400., 1000.));
        rt.update(|s, tx| {
            if pane == PANE {
                scene::show(s, "steps");
            } else {
                crate::live_step_log_scene(s, None);
            }
            tx.focus(pane_key(pane), false);
        });
        let origin = if pane == PANE { "a5" } else { "entry-1" };
        let row = head_key(pane, origin);
        wait_for(&mut rt, "the origin row did not draw", |rt| {
            rect_of(rt, &row).is_some()
        });
        press(&mut rt, if pane == PANE { Key::Up } else { Key::End });
        press(&mut rt, Key::Enter);
        wait_for(&mut rt, "Return did not open the picked step", |rt| {
            picked_in_dialog(rt, origin)
        });
        press(&mut rt, Key::Up);
        assert!(!picked_in_dialog(&rt, origin), "Up did not move the pick");
        press(&mut rt, Key::Down);
        assert!(
            picked_in_dialog(&rt, origin),
            "Down did not return to the last step"
        );
        press(&mut rt, Key::Up);
        press(&mut rt, Key::Escape);
        wait_for(&mut rt, "the original reader did not return", |rt| {
            rect_of(rt, &row).is_some() && rect_of(rt, "step-dialog").is_none()
        });
        rt.update(|_, tx| {
            assert_eq!(
                tx.focused(),
                Some(row.as_str()),
                "Escape did not restore focus to the origin row"
            )
        });
        press(&mut rt, Key::Enter);
        wait_for(
            &mut rt,
            "Return after Escape did not reopen the origin step",
            |rt| picked_in_dialog(rt, origin),
        );
    }
}

#[test]
fn step_log_dialog_asks_for_older_steps_at_the_start() {
    let (mut rt, key, _) = with_page(&recorded_page(131..=220));
    press(&mut rt, Key::End);
    press(&mut rt, Key::Enter);
    wait_for(&mut rt, "the dialog did not reveal its picked row", |rt| {
        picked_in_dialog(rt, "m220")
    });
    settle(&mut rt, 2);
    assert!(
        !asks_older(&mut rt, &key),
        "the dialog asked before the first held step came near"
    );
    for _ in 131..220 {
        press(&mut rt, Key::Up);
    }
    assert!(picked_in_dialog(&rt, "m131"));
    settle(&mut rt, 2);
    assert!(asks_older(&mut rt, &key));
    press(&mut rt, Key::Up);
    assert!(
        picked_in_dialog(&rt, "m131"),
        "the pick stays until they come"
    );
}
