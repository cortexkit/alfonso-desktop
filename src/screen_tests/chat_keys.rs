use super::*;

use alfonso_core::gate::Operation;
use alfonso_core::wire::outbox::{SendState, Sent};
use alfonso_core::wire::residence::Activity;
use alfonso_core::wire::transcript::{self, Message, Readable, Sender, Update};

use crate::chat::pane::Chat;
use crate::views::Component;

const CHAT: &[u8] =
    include_bytes!("../../fixtures/phone-reader-say-v3/04-newest-page-without-say.json");

pub(super) fn rest(rt: &mut Runtime<App>) {
    // The framework's scrollbar hides after a short idle interval.
    rt.frame(2.);
    settle(rt, 12);
    assert_eq!(rt.wake_deadline(), None);
    assert!(!rt.frame(1. / 60.), "an idle chat has no frame due");
}

fn put_chat(s: &mut App, agent: &str, messages: &[Message], level: Level) {
    let name = &s.agent(agent).unwrap().name;
    let chat = Chat::from_messages(messages, name, level, s.zone());
    s.chats.insert(agent.to_string(), chat);
}

fn one_chat(page: transcript::Page) -> (Runtime<App>, String) {
    let mut rt = window_of((1100., 900.));
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    rt.update(|s, tx| {
        s.show_alone(agent.clone());
        put_chat(s, &agent, &page.messages, Level::Conversation);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    (rt, agent)
}

fn chat_recording() -> transcript::Page {
    transcript::page(CHAT).unwrap()
}

fn focus_map(level: Level) -> (Runtime<App>, String, u64, Vec<Message>) {
    let mut rt = window_of((1728., 1080.));
    let mut fixture = None;
    rt.update(|s, tx| {
        let (agent, pane, messages) =
            crate::focus_context_chat(s, tx.window_key(), level, false).unwrap();
        // As the keyboard gives the pane focus, so it rings the picked box.
        tx.focus(pane_key(pane), true);
        fixture = Some((agent, pane, messages));
    });
    settle(&mut rt, 3);
    let (agent, pane, messages) = fixture.unwrap();
    (rt, agent, pane, messages)
}

/// How far the pane's chat is scrolled: how far Rune says its viewport's
/// offset carries the list of rows.
fn offset(rt: &Runtime<App>, pane: u64) -> f32 {
    let list = format!("rows-{pane}");
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(list.as_str()))
        .expect("the chat's list is drawn")
        .scrolled[1]
}

fn replace_messages(rt: &mut Runtime<App>, agent: &str, messages: &[Message]) {
    let (items, origins) =
        crate::chat::live::recorded_items(messages, "", rt.state.model.now, rt.state.zone());
    rt.update(|s, _| {
        let chat = s.chats.get_mut(agent).unwrap();
        chat.set_origins(origins, true);
        chat.replace(
            items,
            false,
            String::new(),
            Made {
                mark: messages.len() as u64,
                messages: messages.len(),
                simple_reads: 0,
                says: false,
            },
        );
    });
    settle(rt, 3);
}

fn append_reply(rt: &mut Runtime<App>, agent: &str, messages: &mut Vec<Message>) {
    let mut new = transcript::page(CHAT).unwrap().messages[0].clone();
    new.message_id = format!("arrived-{}", messages.len());
    messages.push(new);
    replace_messages(rt, agent, messages);
}

#[test]
fn the_ring_stays_on_the_newest_stop_when_another_message_arrives() {
    let (mut rt, agent, pane, mut messages) = focus_map(Level::Everything);
    rt.update(|s, tx| {
        s.edit_shown(|page| page.edit_root(|root| root.show_tab(pane, Component::Chat)));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    let _ = crate::gate::take_attempted();
    press_key(&mut rt, Key::Up);
    assert!(
        rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .ringed()
            .is_some()
    );
    press_key(&mut rt, Key::Down);
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .ringed(),
        None
    );
    press_key(&mut rt, Key::Up);
    let before = rt
        .state
        .chat_reader(crate::state::FIRST, pane, &agent)
        .unwrap()
        .ringed()
        .unwrap()
        .to_owned();
    append_reply(&mut rt, &agent, &mut messages);
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .ringed(),
        Some(before.as_str()),
        "an arrival moved the ring"
    );
    assert!(
        crate::gate::take_attempted().is_empty(),
        "navigation touched the input gate"
    );
}

/// A dialog covers the chat it opens over. The button once painted above
/// the whole window, so it stood in the middle of an ask opened over a chat
/// that was scrolled up, and looked like the ask's own.
#[test]
fn newest_in_chat_is_under_a_dialog_opened_over_the_chat() {
    let (mut rt, _, pane, _) = focus_map(Level::Everything);
    let control = format!("chat-newest-{pane}");
    rt.update(|s, tx| {
        s.edit_shown(|page| page.edit_root(|root| root.show_tab(pane, Component::Chat)));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 3);
    // Tell the chat it is above its end without scrolling it: a real scroll
    // may bring in virtual rows and move the button's place.
    rt.update(|s, _| {
        s.windows
            .get(crate::state::FIRST)
            .chat_ring_positions
            .at_end(&format!("chat-{pane}"))
            .note(false);
    });
    settle(&mut rt, 3);
    let [x, y, w, h] = rect_of(&rt, &control).expect("Newest shows above the chat's end");
    let at = [x + w / 2., y + h / 2.];
    let top = rt.element_at(at[0], at[1]).unwrap();
    assert!(
        top.path().contains(&control),
        "the button is over the chat's rows: {}",
        top.path()
    );
    rt.update(|s, _| {
        let id = s
            .model
            .asks
            .iter()
            .find(|ask| ask.kind == alfonso_core::model::AskKind::Ask)
            .expect("the sample has an ask")
            .id
            .clone();
        assert!(crate::panes::ask_dialog::open(
            s,
            crate::dialog::one_holder::By::Itself(s.windows.first_id()),
            &id
        ));
    });
    settle(&mut rt, 12);
    let surface = rect_of(&rt, crate::dialog::SURFACE).expect("the ask is open");
    assert!(
        surface[0] < at[0]
            && at[0] < surface[0] + surface[2]
            && surface[1] < at[1]
            && at[1] < surface[1] + surface[3],
        "the ask must cover the button for this test to say anything: {surface:?} {at:?}"
    );
    assert!(
        rect_of(&rt, &control).is_some(),
        "the chat is still above its end under the dialog"
    );
    let top = rt.element_at(at[0], at[1]).unwrap();
    assert!(
        top.path().contains(crate::dialog::SURFACE),
        "the chat's button paints over the dialog: {}",
        top.path()
    );
}

#[test]
fn newest_in_chat_is_only_above_the_end_and_its_press_builds_no_rows_or_operation() {
    let (mut rt, agent, pane, mut messages) = focus_map(Level::Everything);
    let viewport = format!("chat-{pane}");
    let control = format!("chat-newest-{pane}");
    rt.update(|s, tx| {
        s.edit_shown(|page| page.edit_root(|root| root.show_tab(pane, Component::Chat)));
        tx.focus(pane_key(pane), false);
        s.windows.get_mut(tx.window_key()).gate.look_only();
    });
    settle(&mut rt, 3);
    assert_eq!(rt.scroll_at_bottom(&viewport), Some(true));
    assert!(
        rect_of(&rt, &control).is_none(),
        "Newest is drawn at the chat's end"
    );
    let rows = kept_rows::List::Chat.count();
    // Hold the viewport still: a real scroll may bring in virtual rows.
    for at_end in [false, true] {
        rt.update(|s, _| {
            s.windows
                .get(crate::state::FIRST)
                .chat_ring_positions
                .at_end(&viewport)
                .note(at_end);
        });
        settle(&mut rt, 3);
        assert_eq!(rect_of(&rt, &control).is_none(), at_end);
        assert_eq!(kept_rows::List::Chat.count(), rows);
    }
    rt.update(|_, tx| tx.scroll_by(viewport.clone(), 0., -4.));
    settle(&mut rt, 3);
    assert_eq!(rt.scroll_at_bottom(&viewport), Some(false));
    let button = rt
        .elements()
        .into_iter()
        .find(|el| el.key.as_deref() == Some(&control))
        .unwrap();
    assert_eq!(button.label.as_deref(), Some("Jump to the newest message"));
    assert!(!button.focusable);
    let _ = crate::gate::take_authorized();
    click(&mut rt, button.rect);
    glide_to_end(&mut rt, &viewport);
    assert_eq!(rt.scroll_at_bottom(&viewport), Some(true));
    assert!(rect_of(&rt, &control).is_none());
    assert!(crate::gate::take_authorized().is_empty());

    let mut new = transcript::page(CHAT).unwrap().messages[0].clone();
    new.message_id = "arrived-at-the-end".into();
    messages.push(new);
    let (items, origins) =
        crate::chat::live::recorded_items(&messages, "", rt.state.model.now, rt.state.zone());
    let end = offset(&rt, pane);
    rt.update(|s, _| {
        let chat = s.chats.get_mut(&agent).unwrap();
        chat.set_origins(origins, true);
        chat.replace(
            items,
            false,
            String::new(),
            Made {
                mark: messages.len() as u64,
                messages: messages.len(),
                simple_reads: 0,
                says: false,
            },
        );
    });
    for _ in 0..6 {
        assert!(
            rect_of(&rt, &control).is_none(),
            "Newest flashed as a message arrived at the end"
        );
        rt.frame(1. / 60.);
    }
    assert!(offset(&rt, pane) > end);
    assert_eq!(rt.scroll_at_bottom(&viewport), Some(true));

    rt.update(|_, tx| {
        tx.focus(pane_key(pane), false);
        tx.scroll_by(viewport.clone(), 0., -60.);
    });
    settle(&mut rt, 3);
    assert!(rect_of(&rt, &control).is_some());
    press_key(&mut rt, Key::End);
    glide_to_end(&mut rt, &viewport);
    assert!(rect_of(&rt, &control).is_none());
    assert_eq!(rt.scroll_at_bottom(&viewport), Some(true));
}

#[test]
fn enter_on_a_report_shows_and_hides_it_and_e_does_nothing() {
    let (mut rt, _) = one_chat(crate::chat::scenes::recorded_failures());
    let older = "line-failed-assistant-7:failed";
    let newest = "line-failed-assistant-8:failed";
    let before = rect_of(&rt, older).unwrap();
    let height = rect_of(&rt, newest).unwrap()[3];
    assert!(top_of(&rt, "Overloaded").is_none());
    press_text(&mut rt, "e");
    assert!(top_of(&rt, "Overloaded").is_none());
    press_key(&mut rt, Key::Up);
    press_key(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Overloaded").is_some());
    assert!(top_of(&rt, "reply failed").is_none());
    assert_eq!(rect_of(&rt, older).unwrap()[3], before[3]);
    assert!(rect_of(&rt, newest).unwrap()[3] > height);
    rest(&mut rt);
    press_key(&mut rt, Key::Enter);
    assert!(top_of(&rt, "Overloaded").is_none());
    assert_eq!(rect_of(&rt, newest).unwrap()[3], height);
    rest(&mut rt);

    let (mut rt, agent) = one_chat(chat_recording());
    let before = rt
        .state
        .chat_reader(crate::state::FIRST, 2, &agent)
        .unwrap()
        .row_keys();
    press_text(&mut rt, "e");
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .unwrap()
            .row_keys(),
        before
    );
    assert!(!rt.elements().iter().any(|e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("said-quote-"))
    }));
    rest(&mut rt);
}

#[test]
fn the_last_stop_can_be_the_new_runs_report() {
    let (mut rt, agent) = one_chat(crate::chat::scenes::recorded_failures());
    let recorded: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../fixtures/phone-reader-run-awaits-v2/03-details-host-retry.json"
    ))
    .unwrap();
    let run: transcript::LastRun =
        serde_json::from_value(recorded["result"]["lastRun"].clone()).unwrap();
    // Put the run's ending under the recorded messages, where the live
    // transcript puts it, without attaching a daemon connection.
    rt.update(|s, _| {
        let page = crate::chat::scenes::recorded_failures();
        let (mut items, origins) =
            crate::chat::live::recorded_items(&page.messages, "", s.model.now, s.zone());
        let ending = crate::chat::live::run_ending(&run, s.model.now, s.zone(), "").unwrap();
        items.push(crate::chat::items::Item::Line(ending));
        let mut chat = Chat::new(items, false, String::new(), Level::Conversation);
        chat.set_origins(origins, true);
        s.chats.insert(agent.clone(), chat);
    });
    settle(&mut rt, 3);
    press_key(&mut rt, Key::End);
    press_key(&mut rt, Key::Up);
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .and_then(|chat| chat.ringed()),
        Some("what-said-run-ending:r2")
    );
    assert!(
        rt.state
            .chat_reader(crate::state::FIRST, 2, &agent)
            .unwrap()
            .ring_in_sight("what-said-run-ending:r2", 2),
        "the run report control was not revealed"
    );
    press_key(&mut rt, Key::Enter);
    assert_eq!(
        crate::chat::pane::hints(&rt.state, crate::state::FIRST, 2, &agent)[0],
        ("Enter", "Hide what it said")
    );
    assert!(rect_of(&rt, "said-quote-run-ending:r2").is_some());
    assert!(top_of(&rt, "Overloaded").is_none());
    rest(&mut rt);
}

#[test]
fn o_does_not_open_approval_even_when_one_waits_on_this_chat() {
    let (mut rt, _) = one_chat(chat_recording());
    rt.update(|s, _| s.model.asks.clear());
    settle(&mut rt, 3);
    press_text(&mut rt, "o");
    assert!(rt.state.windows.first().dialog.is_none());
    rest(&mut rt);
    let mut id = String::new();
    rt.update(|s, tx| {
        id = crate::approval_sample(s, crate::ApprovalScene::Ordinary);
        let agent = s
            .model
            .asks
            .iter()
            .find(|ask| ask.id == id)
            .expect("the recorded approval is open")
            .agent
            .clone();
        s.show_page("Focus");
        s.show_alone(agent);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    assert_eq!(keyboard_at(&rt), Some(pane_key(2)));
    press_text(&mut rt, "o");
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "o opened the waiting approval {id}"
    );
    rest(&mut rt);
}

pub(super) fn waiting() -> (Runtime<App>, String) {
    let (mut rt, agent) = one_chat(chat_recording());
    rt.update(|s, _| {
        let key = ("broca".to_string(), "ses_head".to_string());
        let row = serde_json::from_value(serde_json::json!({
            "agentId": agent, "activity": "busy",
            "residence": { "harness": key.0, "session": key.1, "state": "active" }
        }))
        .unwrap();
        s.data.residences.rows.insert(agent.clone(), row);
        for update in [
            Update::Readable(Readable::Ready),
            Update::Page(
                transcript::page(include_bytes!(
                    "../../fixtures/phone-reader-send-held-v1/06-page-taken.json"
                ))
                .unwrap(),
            ),
            Update::Activity(Activity::Busy),
            Update::Sender(Sender {
                modes: vec!["steer".into()],
                promote: true,
                ..Sender::default()
            }),
        ] {
            s.data.transcripts.apply_test(&key, update);
        }
        for (index, id) in ["c-first", "c-second"].into_iter().enumerate() {
            let mut sent = Sent::for_test("Waiting for the running turn", SendState::Taken);
            sent.id = id.to_string();
            sent.agent = agent.clone();
            (sent.harness, sent.session) = key.clone();
            sent.at = s.model.now + index as i64;
            s.data.outbox.sent.push(sent);
        }
        s.chat_promotions = Some(Vec::new());
    });
    settle(&mut rt, 3);
    assert!(
        rect_of(&rt, "sent-send-now-c-second").is_some(),
        "the newest waiting row offers Send now"
    );
    (rt, agent)
}

pub(super) fn promotions(rt: &Runtime<App>) -> &[(Operation, String)] {
    rt.state.chat_promotions.as_deref().unwrap()
}

fn send_now_key() -> KeyEvent {
    Key::Text("s".into()).into()
}

#[test]
fn s_promotes_the_newest_waiting_message_once_with_the_buttons_operation() {
    let (mut rt, _) = waiting();
    *rt.state.windows.first_mut().gate = Gate::settled(crate::gate::now(&rt.state));
    queue_physical_key(&mut rt, send_now_key(), true, false);
    rt.frame(0.);
    queue_physical_key(&mut rt, send_now_key(), true, true);
    rest(&mut rt);
    let [(by_key, press)] = promotions(&rt) else {
        panic!("expected one send, got {:?}", promotions(&rt));
    };
    assert_eq!(
        (by_key.kind, by_key.target.as_str(), by_key.choice.as_str()),
        ("session.promote_send", "ses_head", "c-second")
    );
    assert!(!press.is_empty());

    let (mut button, _) = waiting();
    *button.state.windows.first_mut().gate = Gate::settled(crate::gate::now(&button.state));
    let at = rect_of(&button, "sent-send-now-c-second").unwrap();
    click(&mut button, at);
    assert_eq!(promotions(&button).len(), 1);
    assert_eq!(&promotions(&button)[0].0, by_key);
    rest(&mut button);
}

#[test]
fn s_sends_nothing_without_a_settled_gate_pass() {
    let (mut rt, _) = waiting();
    *rt.state.windows.first_mut().gate = Gate::default();
    let active_at = crate::gate::now(&rt.state);
    rt.state
        .windows
        .first_mut()
        .gate
        .set_active(0, true, active_at);
    queue_physical_key(&mut rt, send_now_key(), true, false);
    rt.frame(0.);
    assert!(
        promotions(&rt).is_empty(),
        "s sent while the window was settling"
    );

    *rt.state.windows.first_mut().gate = Gate::settled(crate::gate::now(&rt.state));
    queue_physical_key(&mut rt, send_now_key(), true, true);
    rt.frame(0.);
    assert!(
        promotions(&rt).is_empty(),
        "a held s sent without a fresh press"
    );
    rt.state.windows.first_mut().gate.look_only();
    assert!(rt.state.windows.first().gate.looks_only());
    queue_physical_key(&mut rt, send_now_key(), false, false);
    rt.frame(0.);
    queue_physical_key(&mut rt, send_now_key(), true, false);
    rt.frame(0.);
    assert!(promotions(&rt).is_empty(), "a script-driven window sent");
    rest(&mut rt);
}

#[test]
fn a_press_uses_its_windows_time_in_the_frame_that_ends_the_dwell() {
    let (mut first, _) = waiting();
    let (mut second, _) = waiting();
    for rt in [&mut first, &mut second] {
        let active_at = crate::gate::now(&rt.state);
        rt.state
            .windows
            .first_mut()
            .gate
            .set_active(0, true, active_at);
    }
    let second_at = crate::gate::now(&second.state);
    first.frame(0.499);
    queue_physical_key(&mut first, send_now_key(), true, false);
    first.frame(0.);
    assert!(promotions(&first).is_empty(), "the dwell was still running");
    queue_physical_key(&mut first, send_now_key(), false, false);
    first.frame(0.);

    // Queue the press before the frame crosses the boundary. It must read
    // the clock of that frame, not the one in which it was queued.
    queue_physical_key(&mut first, send_now_key(), true, false);
    first.frame(0.001);
    assert_eq!(promotions(&first).len(), 1);
    assert_eq!(crate::gate::now(&second.state), second_at);
    queue_physical_key(&mut second, send_now_key(), true, false);
    second.frame(0.);
    assert!(
        promotions(&second).is_empty(),
        "only the first window settled"
    );
}

#[test]
fn the_panes_letters_typed_in_the_message_box_are_written_and_do_nothing() {
    let (mut rt, agent) = waiting();
    *rt.state.windows.first_mut().gate = Gate::settled(crate::gate::now(&rt.state));
    // The pane's own keys are attached to the whole chat pane, which the
    // message box sits inside: a letter typed in the box must reach only the
    // box.
    focus_message_box(&mut rt);
    for letter in ["s", "e", "o"] {
        press_text(&mut rt, letter);
    }
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, "seo");
    assert!(promotions(&rt).is_empty(), "s typed in the box sent");
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "o typed in the box opened a dialog"
    );
}

#[test]
fn s_with_no_waiting_message_is_inert() {
    let (mut rt, _) = one_chat(chat_recording());
    *rt.state.windows.first_mut().gate = Gate::settled(crate::gate::now(&rt.state));
    rt.state.chat_promotions = Some(Vec::new());
    press_text(&mut rt, "s");
    assert!(promotions(&rt).is_empty());
    rest(&mut rt);
}

// The caret of the field that has the keyboard blinks while the window is
// the active one: the framework paints once when it hides and once when it
// shows. Those two paints a second must be all a blink costs. The app's own
// step runs on every frame, and if it reported a change on a frame where
// nothing arrived, the whole window would be built again twice a second for
// as long as a field has the keyboard. And the blinking must end, so that a
// window left alone comes to rest: the framework holds the caret on after a
// minute without a change.
#[test]
fn a_blinking_caret_builds_nothing_and_stops_after_a_minute() {
    let (mut rt, _) = one_chat(chat_recording());
    // A debug build's self-check builds the view once more on its own; it
    // would be counted below as a build the blink caused.
    rt.check_live_only(false);
    rt.window_focus(true);
    // Past the scrollbar's own short timer, the pane has the keyboard and
    // no field does: nothing asks for a wake.
    rt.frame(2.);
    settle(&mut rt, 12);
    assert_eq!(rt.wake_deadline(), None);

    focus_message_box(&mut rt);
    settle(&mut rt, 3);
    assert!(
        rt.wake_deadline().is_some(),
        "a focused field in the active window asks for no wake: its caret stands still"
    );
    let built = rt.stats.commits;
    for _ in 0..8 {
        rt.frame(0.5);
        assert!(
            rt.wake_deadline().is_some(),
            "the caret stopped blinking within four seconds"
        );
    }
    assert_eq!(
        rt.stats.commits, built,
        "a blink built the window's view again"
    );

    rt.frame(60.);
    rest(&mut rt);
    assert_eq!(rt.stats.commits, built, "the idle minute built the view");
}

fn assert_at_top(rt: &Runtime<App>, pane: u64, row: &str) {
    let view = rect_of(rt, &format!("chat-{pane}")).unwrap();
    let at = rect_of(rt, row).unwrap_or_else(|| panic!("{row} not laid out"));
    assert!(
        (at[1] - view[1]).abs() < 1.,
        "{row}: {at:?}; chat: {view:?}"
    );
}

#[test]
fn context_return_takes_the_message_once_and_does_not_pull_the_chat_back() {
    let (mut rt, agent, pane, mut messages) = focus_map(Level::Everything);
    assert!(rect_of(&rt, &format!("context-map-box-{pane}-5-picked")).is_some());
    press_return(&mut rt, false);
    assert_eq!(
        rt.state
            .view_of(crate::state::FIRST)
            .root
            .pane_tabs(pane)
            .unwrap()
            .0,
        Component::Chat
    );
    assert_at_top(&rt, pane, "m2:0");
    let at = offset(&rt, pane);
    append_reply(&mut rt, &agent, &mut messages);
    assert_at_top(&rt, pane, "m2:0");
    assert!(
        (at - offset(&rt, pane)).abs() < 1.,
        "the chat still followed its end"
    );

    press_key(&mut rt, Key::PageDown);
    rest(&mut rt);
    assert!(
        offset(&rt, pane) > at + 1.,
        "the message request pulled the chat back"
    );
}

#[test]
fn context_return_waits_until_the_messages_row_arrives() {
    let (mut rt, agent, pane, messages) = focus_map(Level::Everything);
    let recent = messages
        .iter()
        .filter(|message| message.message_id != "m2")
        .cloned()
        .collect::<Vec<_>>();
    replace_messages(&mut rt, &agent, &recent);
    press_return(&mut rt, false);
    assert_eq!(
        rt.state
            .windows
            .first()
            .chat_reveals
            .get(&agent)
            .map(String::as_str),
        Some("m2")
    );
    rest(&mut rt);
    replace_messages(&mut rt, &agent, &messages);
    assert_at_top(&rt, pane, "m2:0");
    rest(&mut rt);
}

#[test]
fn context_return_reveals_the_folded_line_and_does_not_open_it() {
    let (mut rt, agent, pane, _) = focus_map(Level::Activity);
    let run = format!("run:{}", crate::chat::call_row::id("m2", "call_read"));
    let rows = rt.state.chats[&agent].row_keys();
    assert!(rows.contains(&run), "{rows:?}");
    press_return(&mut rt, false);
    assert_at_top(&rt, pane, &run);
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .level,
        Level::Activity
    );
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .row_keys(),
        rows
    );
    let opened = format!("s:{}", crate::chat::call_row::id("m2", "call_read"));
    assert!(rect_of(&rt, &opened).is_none());
    rest(&mut rt);
}

#[test]
fn context_return_keeps_a_loaded_but_hidden_message_requested() {
    let (mut rt, agent, pane, _) = focus_map(Level::Conversation);
    press_return(&mut rt, false);
    assert_eq!(
        rt.state
            .chat_reader(crate::state::FIRST, pane, &agent)
            .unwrap()
            .level,
        Level::Conversation
    );
    assert_eq!(
        rt.state
            .windows
            .first()
            .chat_reveals
            .get(&agent)
            .map(String::as_str),
        Some("m2")
    );
    rest(&mut rt);
    rt.update(|s, _| s.chat_pick(crate::state::FIRST, &agent, Level::Activity));
    settle(&mut rt, 3);
    let run = format!("run:{}", crate::chat::call_row::id("m2", "call_read"));
    assert_at_top(&rt, pane, &run);
    rest(&mut rt);
}

#[test]
fn context_return_to_a_message_near_the_end_shows_it_and_keeps_following() {
    let (mut rt, agent, pane, mut messages) = focus_map(Level::Everything);
    let target = messages
        .iter()
        .position(|message| message.message_id == "m2")
        .unwrap();
    let target = messages.remove(target);
    messages.push(target);
    replace_messages(&mut rt, &agent, &messages);
    press_return(&mut rt, false);
    let view = rect_of(&rt, &format!("chat-{pane}")).unwrap();
    let row = rect_of(&rt, "m2:0").expect("the requested message is drawn");
    assert!(row[1] > view[1] + 1. && row[1] + row[3] < view[1] + view[3]);
    let end = offset(&rt, pane);
    append_reply(&mut rt, &agent, &mut messages);
    assert!(offset(&rt, pane) > end + 1.);
    rest(&mut rt);
}

/// A Fonso's number pressed while typing puts the keyboard in that Fonso's
/// message box, not on the button beside it, which Return would press. From the
/// pane itself it stays on the pane.
#[test]
fn a_fonsos_number_takes_the_keyboard_from_one_message_box_to_the_next() {
    let mut rt = window_of((1400., 820.));
    super::focus_message_box(&mut rt);
    let shown = |rt: &Runtime<App>| {
        let agent = rt.state.current_agent(crate::state::FIRST);
        agent.expect("a Fonso").to_owned()
    };
    // The number of a Fonso that isn't shown yet.
    let other = |rt: &Runtime<App>| {
        let list = &rt.state.windows.first().rail_list;
        let order = crate::rail::order(&rt.state.model, Some(list));
        let now = shown(rt);
        let at = order.iter().position(|agent| agent.id != now).unwrap();
        char::from_digit(at as u32 + 1, 10).unwrap()
    };
    for _ in 0..3 {
        let before = shown(&rt);
        let digit = other(&rt);
        press_key(&mut rt, Key::Command(digit));
        settle(&mut rt, 4);
        assert_ne!(shown(&rt), before);
        let in_box = rt.elements().iter().any(|e| e.focused && e.caret.is_some());
        assert!(in_box, "the keyboard is at {:?}", super::keyboard_at(&rt));
    }
    let pane = rt.state.windows.first().chat_typing.expect("the Chat pane");
    rt.update(move |_, tx| tx.focus(pane_key(pane), true));
    settle(&mut rt, 2);
    let digit = other(&rt);
    press_key(&mut rt, Key::Command(digit));
    settle(&mut rt, 4);
    assert_eq!(super::keyboard_at(&rt), Some(pane_key(pane)));
}
