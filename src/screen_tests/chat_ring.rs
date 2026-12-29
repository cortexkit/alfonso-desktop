use super::*;
use crate::chat::{items::Item, levels::Level, pane::Chat};
use alfonso_core::wire::{stop, transcript};

mod walk;

const PANE: u64 = 2;

fn ring<'a>(rt: &'a Runtime<App>, agent: &str) -> Option<&'a str> {
    rt.state
        .chat_reader(crate::state::FIRST, PANE, agent)
        .and_then(|chat| chat.ringed())
}

fn key(key: Key) -> KeyEvent {
    KeyEvent {
        key,
        mods: Mods::default(),
    }
}

fn take_keyboard(rt: &mut Runtime<App>) {
    rt.update(|_, tx| tx.focus(pane_key(PANE), true));
    settle(rt, 3);
    assert_eq!(keyboard_at(rt), Some(pane_key(PANE)));
}

fn assert_message_box_focused(rt: &Runtime<App>, agent: &str) {
    let words = crate::chat::composer::words_key(PANE, agent);
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.focused && element.path.contains(&words))
    );
}

fn working(draft: bool, scripted: bool) -> (Runtime<App>, String, transcript::Key) {
    let (mut rt, agent, session) = running_chat();
    rt.update(|s, _| {
        s.chat_pick(crate::state::FIRST, &agent, Level::Activity);
        if scripted {
            s.windows.first_mut().gate.look_only();
        } else {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        }
        if draft {
            s.chat_draft(crate::state::FIRST, &agent)
                .insert("Keep this draft unsent");
        }
    });
    take_keyboard(&mut rt);
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("now"));
    let chat = rt
        .state
        .chat_reader(crate::state::FIRST, PANE, &agent)
        .unwrap();
    assert!(
        chat.ring_in_sight("now", PANE),
        "Working is not visible: {:?} in {:?}",
        rect_of(&rt, "now"),
        rect_of(&rt, &chat_area(&rt.state, 2))
    );
    if !draft {
        assert!(rect_of(&rt, "stop").is_some());
        assert_eq!(
            rt.state.stop_look(crate::state::FIRST, &agent).control,
            Some(stop::StopControl::Ready)
        );
    }
    let _ = crate::gate::take_authorized();
    (rt, agent, session)
}

#[test]
fn enter_held_a_second_and_a_half_on_working_uses_the_stop_operation_once() {
    let (mut rt, agent, session) = working(false, false);
    let op = stop::operation(&session.1, "r1");
    press_key(&mut rt, Key::Enter);
    assert_eq!(crate::gate::take_authorized(), std::slice::from_ref(&op));
    pass(&mut rt, 1.4);
    assert!(
        rt.state.chat_stop_operations.is_empty(),
        "stopped before a second and a half"
    );
    assert!(
        rt.state
            .stop_look(crate::state::FIRST, &agent)
            .progress
            .is_some(),
        "the pointer control displays the key hold"
    );
    pass(&mut rt, 0.4);
    rt.key_up(key(Key::Enter));
    pass(&mut rt, 3.2);
    assert_eq!(rt.state.chat_stop_operations, [op]);
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn releasing_enter_at_one_second_sends_no_stop() {
    let (mut rt, _, _) = working(false, false);
    press_key(&mut rt, Key::Enter);
    assert!(rt.state.windows.first().holds.is_holding());
    pass(&mut rt, 1.);
    rt.key_up(key(Key::Enter));
    pass(&mut rt, 3.2);
    assert!(
        rt.state.chat_stop_operations.is_empty(),
        "releasing Enter at one second sent Stop"
    );
    assert!(!rt.state.windows.first().holds.is_holding());
}

#[test]
fn a_repeating_enter_starts_no_stop_hold() {
    let (mut rt, _, _) = working(false, false);
    rt.repeat_key(key(Key::Enter));
    rt.frame(0.);
    assert!(
        !rt.state.windows.first().holds.is_holding(),
        "a repeating Enter started a Stop hold"
    );
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn moving_escape_and_leaving_the_pane_cancel_the_working_hold() {
    for reason in [Some(Key::Up), Some(Key::Escape), None] {
        let (mut rt, _, _) = working(false, false);
        press_key(&mut rt, Key::Enter);
        assert!(rt.state.windows.first().holds.is_holding());
        if let Some(key) = &reason {
            press_key(&mut rt, key.clone());
        } else {
            focus_message_box(&mut rt);
            assert_ne!(keyboard_at(&rt), Some(pane_key(PANE)));
        }
        pass(&mut rt, 3.2);
        assert!(
            !rt.state.windows.first().holds.is_holding(),
            "{reason:?} left the hold on"
        );
        assert!(
            rt.state.chat_stop_operations.is_empty(),
            "{reason:?} let the hold send"
        );
    }
}

#[test]
fn a_working_line_out_of_sight_is_revealed_without_starting_the_hold() {
    let (mut rt, agent, chat) = working(false, false);
    let long: Vec<transcript::Message> = (0..50)
        .map(|at| {
            let row = serde_json::json!({
                "messageId": format!("long-{at}"), "ordinal": 100 + at, "role": "user",
                "parts": [{"type": "text", "text": format!("Reading {at}")}],
            });
            serde_json::from_value(row).unwrap()
        })
        .collect();
    rt.update(|s, _| s.data.chat_stores(&chat, &long));
    settle(&mut rt, 4);
    press_key(&mut rt, Key::Home);
    assert!(!sight(&rt, "now"));
    press_key(&mut rt, Key::Enter);
    assert_eq!(ring(&rt, &agent), Some("now"));
    assert!(sight(&rt, "now"));
    rt.repeat_key(key(Key::Enter));
    pass(&mut rt, 3.2);
    assert!(rt.state.chat_stop_operations.is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    rt.key_up(key(Key::Enter));
    press_key(&mut rt, Key::Enter);
    assert!(
        rt.state.windows.first().holds.is_holding(),
        "a fresh Enter acts once Working is revealed"
    );
    rt.key_up(key(Key::Enter));
    rt.frame(0.);
}

#[test]
fn a_scripted_window_starts_no_stop_hold() {
    let (mut rt, _, _) = working(false, true);
    press_key(&mut rt, Key::Enter);
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(crate::gate::take_authorized().is_empty());
    pass(&mut rt, 3.2);
    assert!(rt.state.chat_stop_operations.is_empty());
}

#[test]
fn holding_enter_on_working_with_a_draft_neither_stops_nor_sends_nor_focuses_the_box() {
    let (mut rt, agent, _) = working(true, false);
    assert!(rect_of(&rt, "stop").is_none());
    let before = rt.state.data.outbox.sent.len();
    press_key(&mut rt, Key::Enter);
    for _ in 0..4 {
        pass(&mut rt, 1.);
        rt.repeat_key(key(Key::Enter));
    }
    rt.key_up(key(Key::Enter));
    assert_eq!(keyboard_at(&rt), Some(pane_key(PANE)));
    assert_eq!(ring(&rt, &agent), Some("now"));
    assert_eq!(rt.state.data.outbox.sent.len(), before);
    assert!(rt.state.chat_stop_operations.is_empty());
    assert!(!rt.state.windows.first().holds.is_holding());
    assert!(crate::gate::take_authorized().is_empty());
}

fn chat(items: Vec<Item>, level: Level, size: (f32, f32)) -> (Runtime<App>, String) {
    let mut rt = window_of(size);
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, _| {
        s.show_alone(agent.clone());
        s.put_chat(&agent, Chat::new(items, false, String::new(), level));
        s.windows.first_mut().gate.look_only();
    });
    take_keyboard(&mut rt);
    (rt, agent)
}

fn reply(id: impl Into<String>, text: impl Into<String>) -> Item {
    Item::Reply(crate::chat::items::Said {
        id: id.into(),
        markdown: text.into(),
        rich: None,
        quote: None,
        about: None,
        time: String::new(),
    })
}

fn messages(n: usize) -> Vec<Item> {
    (0..n)
        .map(|i| {
            reply(
                format!("ring-message-{i}"),
                format!("The whole message number {i} is here."),
            )
        })
        .collect()
}

#[test]
fn up_rings_the_newest_down_and_escape_release_it_and_enter_writes_at_rest() {
    let (mut rt, agent) = chat(messages(4), Level::Activity, (900., 700.));
    let _ = crate::gate::take_attempted();
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("said-ring-message-3"));
    press_key(&mut rt, Key::Down);
    assert_eq!(ring(&rt, &agent), None);
    press_key(&mut rt, Key::Up);
    press_key(&mut rt, Key::Escape);
    assert_eq!(ring(&rt, &agent), None);
    assert_eq!(keyboard_at(&rt), Some(pane_key(PANE)));
    press_key(&mut rt, Key::Enter);
    assert_message_box_focused(&rt, &agent);
    assert!(crate::gate::take_attempted().is_empty());
}

#[test]
fn moving_one_ring_rebuilds_at_most_its_two_rows_and_rest_builds_nothing() {
    let (mut rt, agent) = chat(messages(12), Level::Activity, (1200., 900.));
    let mounted = rt.elements().len();
    press_key(&mut rt, Key::Up);
    let before = kept_rows::List::Chat.count();
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("said-ring-message-10"));
    let built = kept_rows::List::Chat.count() - before;
    assert!(
        built <= 2,
        "moving one ring built {built} rows, not just the two it touched"
    );
    println!(
        "chat ring: built {built} rows; mounted elements {} at rest, {} with ring",
        mounted,
        rt.elements().len()
    );
    rt.frame(2.);
    settle(&mut rt, 5);
    let quiet = kept_rows::List::Chat.count();
    assert!(!rt.frame(1. / 60.), "a resting ring asked for a frame");
    assert_eq!(kept_rows::List::Chat.count(), quiet);
}

fn sight(rt: &Runtime<App>, element: &str) -> bool {
    let [_, y, _, height] = rect_of(rt, &chat_area(&rt.state, 2)).unwrap();
    rect_of(rt, element).is_some_and(|[_, top, _, h]| top < y + height && top + h > y)
}

#[test]
fn forty_steps_stay_in_sight_and_down_after_a_wheel_move_rings_the_first_visible_stop() {
    let (mut rt, agent) = chat(messages(70), Level::Activity, (900., 700.));
    for n in (30..70).rev() {
        let id = format!("said-ring-message-{n}");
        press_key(&mut rt, Key::Up);
        assert_eq!(ring(&rt, &agent), Some(id.as_str()));
        assert!(sight(&rt, &id), "{id} is not in sight");
    }
    let [x, y, w, h] = rect_of(&rt, &chat_area(&rt.state, 2)).unwrap();
    rt.wheel(x + w / 2., y + h / 2., 2. * h);
    settle(&mut rt, 3);
    assert!(!sight(&rt, "said-ring-message-30"));
    let first = (0..70)
        .map(|n| format!("said-ring-message-{n}"))
        .find(|id| sight(&rt, id))
        .unwrap();
    press_key(&mut rt, Key::Down);
    assert_eq!(ring(&rt, &agent), Some(first.as_str()));
}

#[test]
fn copy_and_quote_use_the_ringed_message_not_the_newest_message() {
    let (mut rt, agent) = chat(messages(3), Level::Activity, (900., 700.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press_key(&mut rt, Key::Up);
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("said-ring-message-1"));
    // Copying needs the person's own window; the ring helper opens a look-only one.
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.frame(0.);
    let whole = "The whole message number 1 is here.";
    assert_eq!(clipboard.content().unwrap().text(), whole);
    press_text(&mut rt, "q");
    assert_message_box_focused(&rt, &agent);
    assert!(
        rt.elements()
            .iter()
            .any(|element| element.text.as_deref() == Some(whole)
                && element.path.contains("prompt-2"))
    );
}

#[test]
fn the_digits_change_detail_and_horizontal_arrows_do_not() {
    let (mut rt, agent) = chat(messages(1), Level::Activity, (900., 700.));
    for (level, digit) in Level::ALL.into_iter().zip(["1", "2", "3", "4"]) {
        press_text(&mut rt, digit);
        press_key(&mut rt, Key::Left);
        press_key(&mut rt, Key::Right);
        assert_eq!(
            rt.state.detail_of(crate::state::FIRST, PANE, &agent).level,
            level
        );
    }
}

fn one_call(level: Level) -> (Runtime<App>, String) {
    use crate::chat::items::Entry;
    let sample = crate::chat::sample::named("whole").unwrap();
    let call = sample
        .items
        .into_iter()
        .find_map(|item| match item {
            Item::Work { entries, .. } => entries
                .into_iter()
                .find(|entry| matches!(entry, Entry::Call(call) if call.id == "c1")),
            _ => None,
        })
        .unwrap();
    chat(
        vec![
            reply("before", "Before the call"),
            Item::Work {
                id: "work".into(),
                entries: vec![call],
            },
        ],
        level,
        (900., 700.),
    )
}

#[test]
fn enter_on_a_call_opens_its_dialog_and_escape_restores_the_ring_and_keyboard() {
    let (mut rt, agent) = one_call(Level::Everything);
    press_text(&mut rt, "c");
    assert!(rt.state.windows.first().dialog.is_none());
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("row-c1"));
    press_key(&mut rt, Key::Enter);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(crate::dialog::Dialog::Call(_))
    ));
    press_key(&mut rt, Key::Escape);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(keyboard_at(&rt), Some(pane_key(PANE)));
    assert_eq!(ring(&rt, &agent), Some("row-c1"));
}

#[test]
fn right_opens_a_stretch_left_on_its_call_goes_back_and_left_again_shuts_it() {
    let (mut rt, agent) = one_call(Level::Activity);
    press_key(&mut rt, Key::Up);
    let parent = ring(&rt, &agent).unwrap().to_owned();
    assert!(parent.starts_with("run:"));
    assert!(rect_of(&rt, "row-c1").is_none());
    press_key(&mut rt, Key::Right);
    assert_eq!(ring(&rt, &agent), Some(parent.as_str()));
    assert!(rect_of(&rt, "row-c1").is_some());
    press_key(&mut rt, Key::Down);
    assert_eq!(ring(&rt, &agent), Some("row-c1"));
    press_key(&mut rt, Key::Left);
    assert_eq!(ring(&rt, &agent), Some(parent.as_str()));
    press_key(&mut rt, Key::Left);
    assert!(rect_of(&rt, "row-c1").is_none());
    assert_eq!(ring(&rt, &agent), Some(parent.as_str()));
}

#[test]
fn a_pointer_shutting_a_stretch_leaves_its_ring_on_the_line_and_detail_can_keep_the_call() {
    let (mut rt, agent) = one_call(Level::Activity);
    press_key(&mut rt, Key::Up);
    let parent = ring(&rt, &agent).unwrap().to_owned();
    press_key(&mut rt, Key::Right);
    press_key(&mut rt, Key::Down);
    assert_eq!(ring(&rt, &agent), Some("row-c1"));
    let bounds = rect_of(&rt, &parent).unwrap();
    click(&mut rt, bounds);
    assert_eq!(ring(&rt, &agent), Some(parent.as_str()));
    assert!(
        !outlined(&rt, &parent),
        "a click drew the ring on the line it picked"
    );
    take_keyboard(&mut rt);
    press_key(&mut rt, Key::Right);
    press_key(&mut rt, Key::Down);
    press_text(&mut rt, "4");
    assert_eq!(ring(&rt, &agent), Some("row-c1"));
    assert!(outlined(&rt, "row-c1"), "the arrows drew no ring");
}

#[test]
fn a_clicked_line_stays_selected_for_a_screen_reader_without_a_ring_and_up_rings_the_next() {
    let (mut rt, agent) = one_call(Level::Activity);
    press_key(&mut rt, Key::Up);
    let parent = ring(&rt, &agent).unwrap().to_owned();
    press_key(&mut rt, Key::Right);
    press_key(&mut rt, Key::Down);
    let bounds = rect_of(&rt, &parent).unwrap();
    click(&mut rt, bounds);
    assert_eq!(
        ring(&rt, &agent),
        Some(parent.as_str()),
        "the click picked the line"
    );
    assert!(
        selected(&rt, &parent),
        "the line the click picked isn't reported selected"
    );
    assert!(!outlined(&rt, &parent), "the click drew the ring");

    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("said-before"));
    assert!(
        outlined(&rt, "said-before"),
        "Up drew no ring on the line above"
    );
    assert!(selected(&rt, "said-before"));
    assert!(
        !selected(&rt, &parent),
        "two lines report themselves selected"
    );
}

/// Whether the stop `id` reports itself selected to accessibility, which it
/// does whenever the chat's pane holds the keyboard, after a press too.
fn selected(rt: &Runtime<App>, id: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting && e.item_selected && (e.key.as_deref() == Some(id) || e.path.contains(id))
    })
}

/// Whether the stop `id` is drawn with the ring's outline, which the chat
/// draws only while keys, not the pointer, lead.
fn outlined(rt: &Runtime<App>, id: &str) -> bool {
    rect_of(rt, id)
        .is_some_and(|rect| super::accent::outline_painted(rt, rect, rt.state.palette.item_ring))
}

#[test]
fn enter_shows_thinking_whole_and_enter_again_folds_it() {
    use crate::chat::items::{Entry, Reasoning};
    let (mut rt, agent) = chat(
        vec![
            reply("before", "Before the thought"),
            Item::Work {
                id: "work".into(),
                entries: vec![Entry::Reasoning(Reasoning {
                    id: "thought".into(),
                    text: "First line.\n\nSecond line.\n\nThird line.\n\nThe end of the reasoning."
                        .into(),
                    dropped: None,
                })],
            },
        ],
        Level::Work,
        (900., 700.),
    );
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("reasoning-thought"));
    let rect = rect_of(&rt, "reasoning-thought").unwrap();
    assert_eq!(
        crate::chat::pane::hints(&rt.state, crate::state::FIRST, PANE, &agent)[0],
        ("Enter", "Show it whole")
    );
    press_key(&mut rt, Key::Enter);
    assert!(rect_of(&rt, "reasoning-thought").unwrap()[3] > rect[3]);
    press_key(&mut rt, Key::Enter);
    assert_eq!(rect_of(&rt, "reasoning-thought").unwrap()[3], rect[3]);
}

#[test]
fn enter_on_an_ask_card_opens_the_named_ask() {
    let sample = crate::chat::sample::named("asks").unwrap();
    let ask = sample
        .items
        .into_iter()
        .find_map(|item| match item {
            Item::Ask(ask) if !ask.stub && ask.opens.is_some() => Some(ask),
            _ => None,
        })
        .unwrap();
    let id = ask.opens.as_ref().unwrap().ask.clone();
    let stop = format!("ask-{}", ask.id);
    let (mut rt, agent) = chat(vec![Item::Ask(ask)], Level::Activity, (900., 700.));
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some(stop.as_str()));
    assert_eq!(
        crate::chat::pane::hints(&rt.state, crate::state::FIRST, PANE, &agent)[0],
        ("Enter", "Open the ask")
    );
    press_key(&mut rt, Key::Enter);
    let Some(crate::dialog::Dialog::Ask(opened)) = &*rt.state.windows.first().dialog else {
        panic!("Enter did not open the ringed ask");
    };
    assert_eq!(opened.id, id);
}

/// In a narrow chat, what became of an ask reads to its end inside the card,
/// however long the option is that the Fonso went ahead with.
#[test]
fn how_an_ask_ended_stays_inside_its_card() {
    let sample = crate::chat::sample::named("asks").unwrap();
    let mut asks = sample.items.into_iter().filter_map(|item| match item {
        Item::Ask(ask) if !ask.stub && ask.answers.is_empty() => Some(ask),
        _ => None,
    });
    for (open, name) in [(true, "waiting"), (false, "over")] {
        let mut ask = asks
            .find(|ask| (ask.open == Some(true)) == open)
            .unwrap_or_else(|| panic!("the sample has no ask that is {name}"));
        ask.stands = "No answer \u{b7} went ahead with Keep the shop\u{2019}s green for the \
                      whole page, and look at the colours again once the season is over"
            .into();
        let (stands, key) = (ask.stands.clone(), format!("ask-{}", ask.id));
        let (rt, _) = chat(vec![Item::Ask(ask)], Level::Activity, (460., 700.));
        let card = rect_of(&rt, &key).expect("the card is drawn");
        let words = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_ref() == Some(&stands))
            .expect("its last line is drawn");
        let ([x, y, w, h], [left, top, width, height]) = (words.rect, card);
        assert!(
            x >= left && x + w <= left + width,
            "{name}: {x} {w} in {card:?}"
        );
        assert!(
            y >= top && y + h <= top + height,
            "{name}: {y} {h} in {card:?}"
        );
        assert!(h > 30., "{name}: more than one line, {h}");
    }
}

#[test]
fn look_only_ring_copy_leaves_the_clipboard_alone() {
    // The ring helper opens a look-only window, which may not write.
    let (mut rt, agent) = chat(messages(3), Level::Activity, (900., 700.));
    let clipboard = rune::clipboard::memory();
    clipboard.set_text("unchanged");
    rt.use_clipboard(&clipboard);
    press_key(&mut rt, Key::Up);
    press_key(&mut rt, Key::Up);
    assert_eq!(ring(&rt, &agent), Some("said-ring-message-1"));
    rt.key(KeyEvent {
        key: Key::Command('c'),
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    });
    rt.frame(0.);
    assert_eq!(
        clipboard.content().unwrap().text(),
        "unchanged",
        "the look-only window replaced the clipboard"
    );
}
