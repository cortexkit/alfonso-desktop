use alfonso_core::model::ClosedAsk;
use alfonso_core::panes::ask_dialog as rules;
use alfonso_core::wire::asks;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};

use super::*;
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::views::Component;
use crate::{AskScene, ask_scene};

mod diagrams;

/// A window `size` points wide and high with the pinned ask of `scene`
/// open in the dialog.
fn scene(size: (f32, f32), scene: AskScene) -> Runtime<App> {
    let mut rt = window_of(size);
    rt.update(move |s, _| ask_scene(s, scene));
    settle(&mut rt, 3);
    rt
}

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

/// The ask open in the dialog, by its id.
fn opened(rt: &Runtime<App>) -> Option<String> {
    rt.state
        .windows
        .first()
        .dialog
        .as_ref()
        .and_then(|dialog| match dialog {
            Dialog::Ask(opened) => Some(opened.id.clone()),
            _ => None,
        })
}

/// The key of the element that holds the keyboard.
fn keyboard_at(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

fn element(rt: &Runtime<App>, key: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(key) && !el.exiting)
        .unwrap_or_else(|| panic!("{key} is not drawn"))
}

fn threaded_form(width: f32, height: f32) -> Runtime<App> {
    let mut rt = window_of((1100., height));
    rt.update(move |s, _| {
        let mut ask = scenes::long_ask(s, 1);
        ask.q = "Sign-in for the shared calendar".into();
        ask_scene(s, AskScene::Form);
        s.close_dialog(s.windows.first_id());
        let mut form = s.model.asks.pop().unwrap().form.unwrap();
        let first = &mut form.questions[0];
        first.title = "How should the calendar sign in?".into();
        let QuestionKind::Single(options) = &mut first.kind else {
            panic!("a single choice")
        };
        options[1].label = "Give each baker a calendar with their own small sign-in".into();
        options[1].detail =
            Some("About two minutes of work for each baker. Works from the first day.".into());
        ask.form = Some(form);
        let seen = ask.thread.last().unwrap().at_ms;
        scenes::show_long(s, ask, width, Some(seen));
        s.panes.ask_dialog.layout = s.panes.ask_dialog.layout.with_right(rules::RIGHT_MOST);
    });
    settle(&mut rt, 6);
    rt
}

#[test]
fn a_narrow_answer_column_leaves_room_for_the_recommendation() {
    for width in [rules::TWO_COLUMNS, 780., 980.] {
        let rt = threaded_form(width, 1500.);
        let row = element(&rt, "choice-0-1");
        let note = rt
            .elements()
            .into_iter()
            .find(|e| {
                !e.exiting
                    && e.path.starts_with(&row.path)
                    && e.text.as_deref() == Some(rules::RECOMMENDED)
            })
            .unwrap();
        for field in ["label", "detail"] {
            let words = element(&rt, &format!("ask-choice-0-1-{field}"));
            let [x, y, w, h] = words.rect;
            assert!(w >= 90., "{width}: {field} gets just {w} points");
            assert!(!words.text_cut && !note.text_cut);
            assert!(
                x + w <= note.rect[0] + 0.5
                    || y + h <= note.rect[1] + 0.5
                    || y >= note.rect[1] + note.rect[3] - 0.5,
                "{field} overlaps Recommended"
            );
        }
        assert!(
            note.rect[0] >= row.rect[0]
                && note.rect[0] + note.rect[2] <= row.rect[0] + row.rect[2] + 0.5
        );
    }
}

#[test]
fn narrowing_a_thread_at_the_end_keeps_the_latest_reply_and_the_question_in_view() {
    let mut rt = threaded_form(980., 1000.);
    assert_eq!(rt.scroll_at_bottom(thread_column(true)), Some(true));
    rt.set_viewport((740., 1000.), 1.);
    settle(&mut rt, 8);
    let question = element(&rt, "ask-question");
    assert_eq!(question.visible, question.rect);
    assert_eq!(rt.scroll_at_bottom(thread_column(false)), Some(true));
    assert!(element(&rt, &parts::entry_key(24)).visible[3] > 1.);
}

#[test]
fn narrow_form_keys_reveal_questions_without_moving_the_chat() {
    let mut rt = threaded_form(560., 640.);
    let last = parts::entry_key(24);
    let at = element(&rt, &last).rect;
    let view = element(&rt, "ask-answers").rect;
    for (key, target) in [
        (Key::Right, "choice-0-1"),
        (Key::Down, "form-question-1"),
        (Key::Down, "form-question-2"),
        (Key::Up, "form-question-1"),
    ] {
        press(&mut rt, key);
        for _ in 0..60 {
            let r = element(&rt, target);
            if r.rect[1] >= view[1] - 0.5 && r.visible[3] > 10. {
                break;
            }
            rt.frame(1. / 60.);
        }
        let r = element(&rt, target);
        assert!(
            r.rect[1] >= view[1] - 0.5 && r.visible[3] > 10.,
            "{target} not revealed: {:?} in {view:?}",
            r.rect
        );
        assert_eq!(element(&rt, &last).rect, at);
    }
}

#[test]
fn the_newest_clarification_and_form_questions_are_in_sight_together() {
    for width in [
        rules::NARROWEST,
        rules::TWO_COLUMNS - 2.,
        rules::TWO_COLUMNS - 1.,
    ] {
        let mut rt = threaded_form(width, 1500.);
        let id = opened(&rt).unwrap();
        let last = rt
            .state
            .model
            .asks
            .iter()
            .find(|q| q.id == id)
            .unwrap()
            .thread
            .len()
            - 1;
        let entry = parts::entry_key(last);
        let question = element(&rt, "ask-question");
        // The odd-width sheet is centred on a half point at 1×. Rune
        // clips at physical pixels; compare both painted horizontal edges.
        let painted = |[x, y, w, h]: [f32; 4]| [x.round(), y, (x + w).round(), h];
        assert_eq!(
            painted(question.visible),
            painted(question.rect),
            "opening at the latest reply hid the question"
        );
        for key in ["ask-prompt", "ask-form-0-title"] {
            let words = element(&rt, key);
            assert_eq!(words.visible, words.rect);
            assert!(!words.text_cut);
        }
        let choice = element(&rt, "choice-0-0");
        assert_eq!(choice.visible, choice.rect);
        let thread = element(&rt, thread_column(false));
        let [x, y, w, h] = thread.rect;
        assert!(y >= choice.rect[1] + choice.rect[3]);
        assert!(element(&rt, &entry).visible[3] > 1.);
        assert_eq!(rt.scroll_at_bottom(thread_column(false)), Some(true));
        rt.wheel(x + w / 2., y + h / 2., 240.);
        settle(&mut rt, 3);
        assert_eq!(rt.scroll_at_bottom(thread_column(false)), Some(false));
        assert_eq!(element(&rt, "ask-question").rect, question.rect);
        press(&mut rt, Key::End);
        crate::screen_tests::glide_to_end(&mut rt, thread_column(false));
        let bottom = element(&rt, &entry).rect;
        let [x, y, w, h] = choice.rect;
        rt.wheel(x + w / 2., y + h / 2., -240.);
        settle(&mut rt, 3);
        assert!(element(&rt, "ask-question").rect[1] < question.rect[1]);
        assert_eq!(element(&rt, &entry).rect, bottom);
    }
}

/// The foot's buttons have as much room below them as beside them, so they
/// don't crowd the dialog's bottom corner.
#[test]
fn a_foot_with_buttons_has_as_much_room_below_as_beside() {
    let rt = scene((1400., 1000.), AskScene::Plain);
    let [fx, fy, fw, fh] = element(&rt, crate::dialog::FOOT).rect;
    let [bx, by, bw, bh] = element(&rt, send::DISMISS).rect;
    let beside = (fx + fw) - (bx + bw);
    let below = (fy + fh) - (by + bh);
    assert!(
        beside > 0. && (beside - below).abs() < 0.5,
        "beside {beside}, below {below}"
    );
}

#[test]
fn the_ask_head_precedes_the_body_and_only_its_close_button_closes() {
    let mut rt = scene((1400., 1000.), AskScene::Plain);
    let head = element(&rt, crate::dialog::HEAD);
    let creature = element(&rt, "ask-creature");
    let title = element(&rt, HEADER);
    let close = element(&rt, crate::dialog::CLOSE_BUTTON);
    let [x, y, w, _] = head.rect;
    assert_eq!(close.rect, [x + w - 10. - 28., y + 12., 28., 28.]);
    assert_eq!(&creature.rect[2..], &[32., 32.]);
    assert!(creature.path.starts_with(&head.path));
    assert!(title.path.starts_with(&head.path));
    assert_eq!(title.text.as_deref(), Some("Clio asks"));
    assert_eq!(close.label.as_deref(), Some(rules::CLOSE));
    let elements = rt.elements();
    let order = |key| {
        elements
            .iter()
            .position(|el| el.key.as_deref() == Some(key))
            .unwrap()
    };
    assert!(
        order(HEADER) < order("ask-body"),
        "the heading follows the body in reading order"
    );
    let ask = opened(&rt);
    for place in [creature.rect, title.rect] {
        click(&mut rt, place);
        press(&mut rt, Key::Enter);
        assert_eq!(opened(&rt), ask, "pressing in the head closed the ask");
        press(&mut rt, Key::Escape);
    }
    assert_eq!(
        opened(&rt),
        ask,
        "the field's Escape should return to the ask"
    );
    click(&mut rt, close.rect);
    assert!(opened(&rt).is_none());
}

#[test]
fn the_ask_tabs_through_the_body_then_dismiss_send_and_close() {
    let mut rt = scene((1400., 1000.), AskScene::Form);
    let mut stops = Vec::new();
    for _ in 0..100 {
        press(&mut rt, Key::Tab);
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.focused && !el.exiting)
            .unwrap();
        if focused.path.contains("/ask-body/") {
            if stops.last() != Some(&"body") {
                stops.push("body");
            }
        } else {
            match focused.key.as_deref() {
                Some(send::DISMISS) => stops.push(send::DISMISS),
                Some(send::SEND_ANSWERS) => stops.push(send::SEND_ANSWERS),
                Some(crate::dialog::CLOSE_BUTTON) => {
                    stops.push(crate::dialog::CLOSE_BUTTON);
                    break;
                }
                _ => {}
            }
        }
    }
    assert_eq!(
        stops,
        [
            "body",
            send::DISMISS,
            send::SEND_ANSWERS,
            crate::dialog::CLOSE_BUTTON
        ]
    );
}

#[test]
fn the_ask_foot_note_keeps_its_write_failure_ink_and_the_narrow_foot_fits() {
    let mut rt = scene((900., 700.), AskScene::Form);
    crate::screen_tests::read_form(&mut rt);
    let failure = "The answer was not accepted.";
    rt.update(move |s, _| {
        let Some(Dialog::Ask(ask)) = &mut *s.windows.first_mut().dialog else {
            panic!("the form is open")
        };
        ask.exchange.failure = Some(failure.into());
    });
    settle(&mut rt, 3);
    let foot = element(&rt, crate::dialog::FOOT);
    let [x, y, w, h] = foot.rect;
    for key in ["ask-status", send::DISMISS, send::SEND_ANSWERS] {
        let item = element(&rt, key);
        let [left, top, width, height] = item.rect;
        assert!(
            item.path.starts_with(&foot.path),
            "{key} is not in the foot"
        );
        assert!(
            left >= x && left + width <= x + w && top >= y && top + height <= y + h,
            "{key} is clipped by the foot"
        );
        assert_eq!(item.visible, item.rect, "{key} is clipped in the window");
    }
    let note = element(&rt, "ask-status");
    assert_eq!(note.text.as_deref(), Some(failure));
    assert_eq!(
        note.text_color,
        Some(rt.state.palette.danger),
        "the ask's write failure must not be drawn in quiet ink"
    );
    assert_eq!(
        element(&rt, send::SEND_ANSWERS).label.as_deref(),
        Some(rules::SEND_ANSWERS)
    );
}

#[test]
fn an_option_answer_on_its_way_is_the_ask_foot_note() {
    let mut rt = scene((900., 700.), AskScene::Plain);
    rt.update(|s, _| {
        let Some(Dialog::Ask(ask)) = &mut *s.windows.first_mut().dialog else {
            panic!("the ask is open")
        };
        ask.exchange.sending = true;
    });
    settle(&mut rt, 3);
    let foot = element(&rt, crate::dialog::FOOT);
    let note = element(&rt, "ask-status");
    assert!(note.path.starts_with(&foot.path));
    assert_eq!(note.text.as_deref(), Some(rules::SENDING_ANSWER));
    assert!(rect_of(&rt, send::DISMISS).is_none());
    assert!(rect_of(&rt, send::SEND_ANSWERS).is_none());
}

/// A waiting ask is drawn from the fleet's asks as they change: an agent's
/// edit shows at once with a note saying so, and once the ask leaves every
/// list the dialog says it is no longer waiting, keeping what it asked.
#[test]
fn a_waiting_ask_follows_its_edits_and_says_when_it_was_answered_elsewhere() {
    let mut rt = scene((1400., 900.), AskScene::Plain);
    let id = opened(&rt).unwrap();
    let edited = "Deploy the release tonight instead?";
    let changed = id.clone();
    rt.update(move |s, _| {
        let ask = s
            .model
            .asks
            .iter_mut()
            .find(|ask| ask.id == changed)
            .unwrap();
        ask.q = edited.into();
    });
    settle(&mut rt, 2);
    assert!(top_of(&rt, edited).is_some(), "the edit doesn't show");
    let name = {
        let ask = rt.state.model.asks.iter().find(|ask| ask.id == id).unwrap();
        rules::asker_name(ask, rt.state.model.agent(&ask.agent))
    };
    let note = rules::changed_note(
        &name,
        rt.state.model.now,
        false,
        rt.state.model.now,
        rt.state.zone(),
    );
    assert!(top_of(&rt, &note).is_some(), "no note of the edit: {note}");
    assert_eq!(
        element(&rt, "ask-status").text.as_deref(),
        Some(note.as_str())
    );
    assert!(rect_of(&rt, "dismiss").is_some());
    assert!(rect_of(&rt, QUESTION).is_some());
    press(&mut rt, Key::Text("q".into()));
    assert_eq!(keyboard_at(&rt).as_deref(), Some("input"));

    let gone = id.clone();
    rt.update(move |s, _| s.model.asks.retain(|ask| ask.id != gone));
    settle(&mut rt, 2);
    assert!(top_of(&rt, rules::NO_LONGER_WAITING).is_some());
    assert!(
        rect_of(&rt, QUESTION).is_none(),
        "the ended ask still draws the question field"
    );
    assert_eq!(keyboard_at(&rt).as_deref(), Some(SURFACE));
    assert!(
        top_of(&rt, edited).is_some(),
        "what it asked left the screen"
    );
    assert!(
        rect_of(&rt, "dismiss").is_none(),
        "a finished ask offers Dismiss"
    );
    assert_eq!(opened(&rt), Some(id));
}

/// A closed ask opens with what its row holds, asks for its whole read
/// once while the dialog is open, says so while it is read, and then shows
/// it. Opening it again reads it again.
#[test]
fn a_closed_ask_takes_its_whole_read_once_while_open() {
    let mut rt = window_of((1400., 900.));
    let reply: serde_json::Value = serde_json::from_str(include_str!(
        "../../../fixtures/ask-closed-v1/dismissed-with-note.json"
    ))
    .unwrap();
    let read = asks::closed(&serde_json::to_vec(&reply["reply"]).unwrap());
    let Ok(Some((ask, _))) = &read else {
        panic!("the pinned closed ask reads")
    };
    let row = ClosedAsk {
        id: ask.id.clone(),
        question: ask.q.clone(),
        outcome: "dismissed".into(),
        answer: None,
        closed_at: rt.state.model.now - 3_600_000,
        ..ClosedAsk::default()
    };
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let (open_agent, open_row) = (agent.clone(), row.clone());
    rt.update(move |s, _| {
        open_closed(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &open_agent,
            &open_row,
        );
    });
    settle(&mut rt, 2);
    assert_eq!(
        read_due(&rt.state, crate::state::FIRST).map(|(id, _)| id),
        Some(row.id.clone()),
        "no read is due"
    );
    assert!(rect_of(&rt, "ask-outcome").is_some(), "no outcome");
    for control in ["option-1", "dismiss", "send-answers", QUESTION, OWN_WORDS] {
        assert!(
            rect_of(&rt, control).is_none(),
            "a closed ask offers {control}"
        );
    }
    assert!(rect_of(&rt, "ask-outcome-note").is_none());

    rt.update(|s, _| read_asked(s, crate::state::FIRST, true));
    settle(&mut rt, 2);
    assert_eq!(
        read_due(&rt.state, crate::state::FIRST),
        None,
        "the read is asked for twice"
    );
    assert!(top_of(&rt, rules::READING_REST).is_some());

    let (id, landed) = (row.id.clone(), read.clone());
    rt.update(move |s, _| s.data.closed_ask_reads.push((id, landed)));
    settle(&mut rt, 2);
    assert!(top_of(&rt, rules::READING_REST).is_none());
    assert!(
        rect_of(&rt, "ask-outcome-note").is_some(),
        "the dismissal's note from the whole read doesn't show"
    );

    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    rt.update(move |s, _| {
        open_closed(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &agent,
            &row,
        );
    });
    settle(&mut rt, 2);
    assert!(
        read_due(&rt.state, crate::state::FIRST).is_some(),
        "a new opening reads it again"
    );
    rt.update(|s, _| read_asked(s, crate::state::FIRST, false));
    settle(&mut rt, 2);
    assert!(top_of(&rt, &rules::unread_without_link()).is_some());
}

/// The dialog holds its answer and its details in two columns when wide
/// enough for them, and in one column, the answer first, when not.
#[test]
fn the_dialog_takes_two_columns_when_it_is_wide_enough_and_one_when_not() {
    let rt = scene((1400., 900.), AskScene::Plain);
    let left = rect_of(&rt, "ask-sections").expect("the answer's column");
    let right = rect_of(&rt, "ask-details").expect("the details' column");
    assert!(right[0] >= left[0] + left[2] + rules::BETWEEN - 0.5);
    let (left_width, right_width) = rules::column_widths(980., AskLayout::default());
    assert_eq!((left[2], right[2]), (left_width, right_width));

    let rt = scene((760., 600.), AskScene::Plain);
    assert!(rect_of(&rt, "ask-sections").is_some());
    assert!(rect_of(&rt, "ask-details").is_none(), "two columns in 760");
    let question = rect_of(&rt, "ask-question").unwrap();
    let option = rect_of(&rt, "option-1").unwrap();
    assert!(question[1] < option[1], "the answer comes first");
}

/// While one of a form's files is open, Left and Right step through the files
/// rather than the form's choices; Esc gives the arrows back to the form.
#[test]
fn a_forms_open_file_steps_to_the_next_file_by_arrow() {
    let mut rt = scene((1400., 900.), AskScene::Files);
    let reading = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.reading_at,
        _ => panic!("the ask dialog closed"),
    };
    // The sample with files has no form, so give the held ask one too: the
    // dialog takes the model's copy again when it changes.
    let form = alfonso_core::model::Form {
        revision: 1,
        questions: Vec::new(),
        earlier: Vec::new(),
    };
    rt.update(|s, tx| {
        if let Some(Dialog::Ask(opened)) = &mut *s.windows.get_mut(tx.window_key()).dialog {
            opened.taken.form = Some(form.clone());
            let id = opened.id.clone();
            for ask in s.model.asks.iter_mut().filter(|ask| ask.id == id) {
                ask.form = Some(form.clone());
            }
        }
        set_reading(s, Some(0), Some(tx));
    });
    settle(&mut rt, 3);
    assert_eq!(reading(&rt), Some(0));
    assert!(
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.taken.form.is_some()),
        "the ask lost its form"
    );
    press(&mut rt, Key::Right);
    assert_eq!(reading(&rt), Some(1), "Right didn't step to the next file");
    press(&mut rt, Key::Left);
    assert_eq!(reading(&rt), Some(0), "Left didn't step back");
    press(&mut rt, Key::Escape);
    assert_eq!(reading(&rt), None, "Esc didn't go back to the details");
    press(&mut rt, Key::Right);
    assert_eq!(reading(&rt), None, "Right opened a file from the details");
}

/// Arrow keys move through form questions. Space and Return pick a choice
/// without sending anything. Tab reaches the text fields, and Escape gives the
/// keyboard back to the dialog.
#[test]
fn a_form_moves_by_its_keys_and_space_picks_a_choice() {
    let mut rt = scene((1400., 900.), AskScene::Form);
    let before = rt.state.model.asks.clone();
    let reached = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => (opened.reached.question, opened.reached.keyed),
        _ => panic!("the ask dialog closed"),
    };
    let picked = |rt: &Runtime<App>| match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.picks[0].clone(),
        _ => panic!("the ask dialog closed"),
    };
    assert_eq!(keyboard_at(&rt).as_deref(), Some(SURFACE));
    assert_eq!(reached(&rt), (0, false));
    press(&mut rt, Key::Down);
    assert_eq!(reached(&rt), (1, true));
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_eq!(
        reached(&rt),
        (0, true),
        "the cursor passed the first question"
    );
    // The first question starts at the agent's recommendation, its second
    // option; Space picks the first, as Return does.
    assert_eq!(
        picked(&rt),
        answer::Entered::Choice(Some(answer::Pick::Option("project".into())), String::new())
    );
    press(&mut rt, Key::Text(" ".into()));
    assert_eq!(
        picked(&rt),
        answer::Entered::Choice(Some(answer::Pick::Option("admin".into())), String::new())
    );
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Enter);
    assert_eq!(
        picked(&rt),
        answer::Entered::Choice(Some(answer::Pick::Option("project".into())), String::new())
    );
    assert_eq!(rt.state.model.asks, before, "a pick sent something");

    press(&mut rt, Key::Tab);
    let in_field = |rt: &Runtime<App>| {
        let focused = rt
            .elements()
            .into_iter()
            .find(|element| element.focused && !element.exiting)
            .map(|element| element.rect)
            .expect("something holds the keyboard");
        (0..6).any(|index| {
            rect_of(rt, &parts::form_field(index)).is_some_and(|field| {
                (field[0]..=field[0] + field[2]).contains(&focused[0])
                    && (field[1]..=field[1] + field[3]).contains(&focused[1])
            })
        })
    };
    assert!(in_field(&rt), "Tab didn't reach a form field");
    press(&mut rt, Key::Escape);
    assert_eq!(keyboard_at(&rt).as_deref(), Some(SURFACE));
    assert!(opened(&rt).is_some(), "Escape in a field closed the dialog");
    assert_eq!(
        rt.state.model.asks, before,
        "typing in a field changed the ask"
    );
}

#[test]
fn ask_menus_copy_a_thread_message_or_selection_and_restore_dialog_focus() {
    use crate::screen_tests::menus::{dismiss, labels, pick, secondary};
    let mut rt = scene((1728., 1080.), AskScene::Replied);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    let thread = "placeholder-agent-entry-one";
    let hit = rect_of(&rt, "ask-bubble-1").expect("the first reply's bubble");
    secondary(&mut rt, hit);
    assert_eq!(labels(&rt), ["Copy message", "Quote message"]);
    pick(&mut rt, "Copy message");
    assert_eq!(clipboard.content().unwrap().text(), thread);
    assert!(opened(&rt).is_some());
    secondary(&mut rt, hit);
    dismiss(&mut rt, false);
    assert!(
        opened(&rt).is_some(),
        "the outside press dismissed only the menu"
    );

    let heading = rect_of(&rt, HEADER).expect("the dialog heading");
    secondary(&mut rt, heading);
    assert!(labels(&rt).is_empty());
    rt.update(|_, tx| tx.select_all_text("ask-bubble-1"));
    settle(&mut rt, 3);
    secondary(&mut rt, heading);
    assert_eq!(labels(&rt), ["Copy", "Quote"]);
    press(&mut rt, Key::Escape);
    assert!(labels(&rt).is_empty());
    assert!(
        opened(&rt).is_some(),
        "Esc belongs to the menu, not the dialog"
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(SURFACE))
    );
}

/// A card in a chat opens the ask it names. One that waits opens to answer;
/// one that no longer waits and isn't in the Alfonso's closed asks opens
/// read only, saying how the card knows it ended.
#[test]
fn a_chat_card_opens_the_ask_it_names() {
    use crate::chat::items::Opens;
    let mut rt = window_of((1400., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let waiting = rt
        .state
        .model
        .open_asks(Some(&agent))
        .iter()
        .find(|ask| ask.kind == alfonso_core::model::AskKind::Ask)
        .map(|ask| (ask.id.clone(), ask.q.clone()))
        .expect("the sample's Fonso has an ask");
    let names = |ask: &str, outcome: &str, closed_at| Opens {
        ask: ask.into(),
        outcome: outcome.into(),
        answer: None,
        closed_at,
    };
    let (shown, card) = (agent.clone(), names(&waiting.0, "answered", 0));
    let question = waiting.1.clone();
    rt.update(move |s, _| {
        super::open_from_chat(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &shown,
            &card,
            &question,
        );
    });
    settle(&mut rt, 2);
    assert_eq!(opened(&rt), Some(waiting.0));
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => assert!(opened.closed.is_none(), "opened read only"),
        _ => unreachable!(),
    }
    press(&mut rt, Key::Escape);

    let now = rt.state.model.now;
    let (shown, card) = (agent, names("ask_gone", "dismissed", now - 7_200_000));
    rt.update(move |s, _| {
        super::open_from_chat(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &shown,
            &card,
            "Which gate?",
        );
    });
    settle(&mut rt, 2);
    assert_eq!(opened(&rt).as_deref(), Some("ask_gone"));
    let row = match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.closed.as_ref().expect("opened to answer"),
        _ => unreachable!(),
    };
    assert_eq!(
        (row.row.outcome.as_str(), row.row.closed_at),
        ("dismissed", now - 7_200_000)
    );
}

/// An Alfonso's Asks pane opens a waiting ask by a press on its card and
/// by Return, and a closed one read only by Return on its row.
#[test]
fn the_asks_pane_opens_an_ask_by_press_and_by_return() {
    let mut rt = window_of((520., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    // The first ordinary ask: an approval card has no dialog here yet.
    let (at, first) = rt
        .state
        .model
        .open_asks(Some(&agent))
        .iter()
        .enumerate()
        .find(|(_, ask)| ask.kind == alfonso_core::model::AskKind::Ask)
        .map(|(at, ask)| (at, ask.id.clone()))
        .expect("the sample's Fonso has an ask");
    let shown = agent.clone();
    rt.update(move |s, _| s.show_pane_alone(shown, Component::Asks));
    settle(&mut rt, 2);
    let card = rect_of(&rt, &format!("ask-{first}")).expect("the ask's card");
    click(&mut rt, card);
    settle(&mut rt, 2);
    assert_eq!(opened(&rt), Some(first.clone()));
    press(&mut rt, Key::Escape);
    assert!(opened(&rt).is_none());

    for _ in 0..=at {
        press(&mut rt, Key::Text("j".into()));
    }
    press(&mut rt, Key::Enter);
    assert_eq!(opened(&rt), Some(first), "Return opens the ask reached");
    press(&mut rt, Key::Escape);

    let closed_agent = agent.clone();
    rt.update(move |s, _| {
        let now = s.model.now;
        s.model.closed_asks.insert(
            closed_agent,
            vec![ClosedAsk {
                id: "closed-one".into(),
                question: "Which design for the list?".into(),
                outcome: "answered".into(),
                answer: Some("The smaller one".into()),
                closed_at: now - 7_200_000,
                ..ClosedAsk::default()
            }],
        );
    });
    press(&mut rt, Key::Text("c".into()));
    press(&mut rt, Key::Text("j".into()));
    press(&mut rt, Key::Enter);
    assert_eq!(opened(&rt).as_deref(), Some("closed-one"));
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => assert!(opened.closed.is_some(), "opened as waiting"),
        _ => unreachable!(),
    }
}

/// A recommended answer shares a baseline with its note. The answer's
/// column can be wide even if its text was left at the width of a temporary
/// measurement. Check the text itself, including on return to a cached width.
#[test]
fn a_recommended_answer_keeps_its_letters_inside_the_card() {
    for scale in [1., 2.] {
        let mut rt = crate::screen_tests::window_at_scale((1440., 960.), scale);
        rt.update(|s, _| {
            let mut ask = scenes::long_ask(s, 1);
            ask.thread.clear();
            let template = ask.options[0].clone();
            ask.options = [
                "Print the map in the next edition",
                "Keep the printed guide as it is and update only the online map",
                "Decide after the next walk",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, label)| alfonso_core::model::AskOption {
                label: label.to_owned(),
                rec: i == 0,
                detail: None,
                ..template.clone()
            })
            .collect();
            ask.default = Some(ask.options[1].label.clone());
            scenes::show_long(s, ask, 1210., None);
        });
        for right in [0.5, 0.65, rules::RIGHT_MOST, 0.5] {
            rt.update(move |s, _| {
                s.panes.ask_dialog.layout = s.panes.ask_dialog.layout.with_right(right);
            });
            settle(&mut rt, 3);
            let card = element(&rt, "option-1");
            let words = element(&rt, "ask-option-0-label");
            let note = rt
                .elements()
                .into_iter()
                .find(|e| {
                    !e.exiting
                        && e.path.starts_with(&card.path)
                        && e.text.as_deref() == Some(rules::RECOMMENDED)
                })
                .unwrap();
            let [x, y, w, h] = words.rect;
            let [ink, height] = words.text_size.unwrap();
            assert!(
                ink > 90. && height <= h + 1.,
                "{ink} × {height} inside {w} × {h}"
            );
            assert!(x + w <= note.rect[0] + 0.5 || y + h <= note.rect[1] + 0.5);
            assert!(y + h <= card.rect[1] + card.rect[3]);
            assert!(!words.text_cut && !note.text_cut);
            if right == 0.5 {
                assert!(w > 350. && h < 30., "the short answer fits on one line");
            }
        }
    }
}

/// A first press on an option changes only that option's colour and adds
/// the tag asking for the second press. The tag sits on the card's edge,
/// outside the row's layout: placed in the row, it took width from the
/// option's words, so a long option re-wrapped and everything under it
/// moved just as the person aimed the second press.
#[test]
fn readying_an_option_moves_and_rewraps_nothing() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| crate::ask_long_options_scene(s, None));
    settle(&mut rt, 3);
    let keys = [
        send::option_key(0),
        send::option_key(1),
        send::option_key(2),
        QUESTION.to_owned(),
    ];
    let places = |rt: &Runtime<App>| {
        keys.iter()
            .map(|key| element(rt, key).rect)
            .collect::<Vec<_>>()
    };
    let at_rest = places(&rt);
    assert!(top_of(&rt, rules::RECOMMENDED).is_some());
    // The recommended option last: its "Recommended" must stay beside the tag.
    for readied in [1, 0] {
        rt.update(move |s, _| picture_readied(s, crate::state::FIRST, readied));
        settle(&mut rt, 3);
        let tag = format!("option-{}-tag", readied + 1);
        assert!(rect_of(&rt, &tag).is_some(), "{tag} is not drawn");
        assert_eq!(
            places(&rt),
            at_rest,
            "readying option {} moved or resized a row",
            readied + 1
        );
        assert!(
            top_of(&rt, rules::RECOMMENDED).is_some(),
            "readying option {} hid the recommendation",
            readied + 1
        );
    }
}

/// A form's choices are cards as the phone draws them: the picked one in
/// the ask's wash, the others on the plain sheet, and no "1 of 4" line
/// above a question.
#[test]
fn a_form_choice_takes_the_ask_wash_only_while_picked_and_questions_carry_no_count() {
    let rt = scene((1400., 1000.), AskScene::Form);
    let (wash, sheet) = (rt.state.palette.ask_wash, rt.state.palette.sheet);
    // The form this scene opens recommends its second route, so that
    // route starts picked.
    assert_eq!(element(&rt, "choice-0-1").fill, wash);
    assert_eq!(element(&rt, "choice-0-0").fill, sheet);
    let count = rt.elements().into_iter().find(|el| {
        el.text
            .as_deref()
            .is_some_and(|text| text.trim().starts_with("1 of "))
    });
    assert!(
        count.is_none(),
        "a question still shows its place: {count:?}"
    );
}

/// Each earlier answer stands under its question, so a long question never
/// squeezes its answer into a narrow column beside it.
#[test]
fn an_earlier_answer_stands_under_its_question() {
    let mut rt = window_of((1400., 1000.));
    rt.update(|s, _| super::scenes::form_after_a_round(s));
    settle(&mut rt, 3);
    let [_, ty, _, th] = element(&rt, "ask-earlier-0-title").rect;
    let [ax, ay, ..] = element(&rt, "ask-earlier-0-answer").rect;
    let [tx, ..] = element(&rt, "ask-earlier-0-title").rect;
    assert!(ay >= ty + th - 0.5, "the answer starts beside its question");
    assert!(
        (ax - tx).abs() < 0.5,
        "the answer isn't aligned under its question"
    );
}

/// A thread has no line naming each day, and an ask can wait for weeks, so
/// an entry written on another day says its day beside its time, while one
/// written today says the time alone.
#[test]
fn a_thread_entry_from_another_day_shows_its_date() {
    let mut rt = window_of((1400., 900.));
    rt.update(|s, _| {
        ask_scene(s, AskScene::Replied);
        s.close_dialog(crate::state::FIRST);
        let now = s.model.now;
        let ask = s.model.asks.last_mut().unwrap();
        assert!(ask.thread.len() > 1, "the scene's thread has one entry");
        ask.thread[0].at_ms = now - 21 * 86_400_000;
        let last = ask.thread.len() - 1;
        ask.thread[last].at_ms = now - 60_000;
        let id = ask.id.clone();
        assert!(open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    let zone = rt.state.zone();
    let now = rt.state.model.now;
    let (old, new) = {
        let thread = &rt.state.model.asks.last().unwrap().thread;
        (thread[0].at_ms, thread[thread.len() - 1].at_ms)
    };
    // Three weeks back stays in the same year as the scenes' fixed day.
    let dated = format!(
        "{} {}",
        alfonso_core::model::day(old, zone),
        alfonso_core::model::clock(old, zone)
    );
    let today = alfonso_core::model::clock(new, zone);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    while top_of(&rt, &dated).is_none() || top_of(&rt, &today).is_none() {
        assert!(
            std::time::Instant::now() < deadline,
            "the thread doesn't show \u{201c}{dated}\u{201d} for the entry from three weeks ago \
             and \u{201c}{today}\u{201d} for today's, at {now}"
        );
        rt.frame(0.);
    }
}
